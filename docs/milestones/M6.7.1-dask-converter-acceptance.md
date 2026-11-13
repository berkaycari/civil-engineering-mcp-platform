# M6.7.1 — Isolated DASK `engineering-v1` Converter & Unit/CI Foundation Acceptance Record

**Date:** 2026-11-13  
**Branch:** `main`  
**Baseline:** M6.6 accepted (`8820f9728e8307559197e5baacfefe8af7408e85`)  
**Status:** **ACCEPTED** (Offline DASK `engineering-v1` 1.0–1.4 converter, deterministic ID mapping, `cemp-units` acceleration & mass `"g"` disambiguation, read-only MCP drift audit, local Rust/C#/Python gates, and 3-OS GitHub Actions CI integration verified)

---

## 1. Scope & Architectural Isolation

M6.7.1 establishes the isolated ingestion and conversion foundation for DASK competition `engineering-v1` models without prematurely coercing 2D/composite building components into 1D `StructuralModel` abstractions and without coupling any core CEMP crate to DASK conventions:

1. **Isolated crate (`crates/cemp-dask`):** Added `cemp-dask` to the Cargo workspace. Depends strictly downward on `cemp-structural` and `cemp-units`. Zero DASK-specific imports or dependencies were introduced into `cemp-structural`, `cemp-adapter-api`, or `cemp-project`.
2. **Non-coercive 1D projection:** Only genuinely 1D `rod` parts (`DaskModel.parts` with `kind == "rod"`) are projected into `DaskConversionOutput.partial_structural_model`. All 2D wall panels, gusset plates, composite wall assemblies, floor plates, hardware boxes, bridges, and access openings remain in `DaskIntermediateModel`, receive explicit `EntityDispositionStatus::{Complete, Partial, Unsupported}` dispositions, and emit M6.6 `UnsupportedEntityNotice` records (`Panel2D`, `GussetPlate`, `WallAssembly`, `FloorPlate`, `NonLinearSupportOrHinge`, `Other`) so nothing is silently flattened.
3. **Honest completeness classification:** `ConversionCompleteness` strictly distinguishes `Complete` (all entities mapped cleanly), `Partial` (1D structural graph mapped while unsupported/extra data remains recorded), and `Unsupported` (zero convertible members, e.g. panel-only layouts).
4. **M6.5 & M6.6 preservation:** No changes were made to accepted M6.5 results extraction contracts or M6.6 `cemp_structural_verify` safety gates, approval tokens, HMAC nonces, or permission boundaries. No live RFEM mutations/solves or DASK workspace file mutations were performed.

---

## 2. Implemented Engineering & Data Safety Controls

### 2.1 Supported Schema Range & Integrity Validation (`crates/cemp-dask/src/schema.rs`, `validation.rs`)
- Parses DASK `engineering-v1` payloads across `1.0.0`, `1.1.0`, `1.2.0`, `1.3.0`, and `1.4.0` (`DaskSchemaVersion`).
- Fails closed on missing `schemaVersion`, unsupported schema versions, empty/duplicate IDs, dangling cross-references (`nodeA`/`nodeB`, `sectionId`, `levelId`, `wallPartId`/`panelId`, `gussetId`, `recordId`, `endMemberIds`, joint `partIds`, opening references), and non-finite coordinates or numerical parameters (`NaN`, `±Inf`).

### 2.2 Deterministic & Strictly Reversible Entity ID Mapping (`crates/cemp-dask/src/id_map.rs`)
- `DaskEntityIdMap` constructs sequential collision-free `u32` IDs (`1..=N`) per `DaskEntityKind` in sorted canonical lexicographic order after duplicate/empty ID validation.
- Supports bidirectional lookup (`get_cemp_id`, `get_dask_id`), re-indexing after deserialization, and deterministic digesting (`canonical_sha256`), guaranteeing JSON key/array ordering differences cannot drift IDs and eliminating hash-collision risks.

### 2.3 Dimension-Safe Units & `g` vs `g₀` Disambiguation (`crates/cemp-units`, `crates/cemp-dask/src/units.rs`)
- Extended `cemp-units` (`crates/cemp-units/src/lib.rs`, `engineering.rs`) with `Dimension::Acceleration`, `MeterPerSecondSquared` (`m/s²`), `StandardGravityG` (`g₀`, `STANDARD_GRAVITY_M_S2 = 9.80665`), `Gal` (`cm/s²`), and typed aliases (`AccelerationMps2`, `AccelerationG`, `AccelerationGal`).
- Preserved `EngineeringUnit::parse("g") == Some(EngineeringUnit::G)` (`Dimension::Mass`) and added `EngineeringUnit::parse_for_dimension(symbol, expected)` so mass `"g"` (`0.001 kg`) and seismic gravity factor `"g₀"` (`9.80665 m/s²`) cannot be conflated.
- `cemp-dask` validates explicit root unit metadata (`units.length == "mm"`, `units.mass == "g"`, and compatible force/angle declarations) and performs checked conversions via `cemp-units`: `mm_to_meters`, `mm_positive_to_meters`, `grams_to_kilograms`, `deg_to_radians`, `gravity_g_to_mps2`, `box_size_mm_to_si`, and `rectangular_section_mm_to_si`.

### 2.4 Lossless Intermediate Preservation & Provenance (`crates/cemp-dask/src/converter.rs`)
- `DaskIntermediateModel` (`schema_version: DASK_INTERMEDIATE_SCHEMA_VERSION`) preserves raw bytes SHA-256, `levels`, `nodes`, `sections`, `rods`, `panels`, `wall_assemblies`, `floor_plates`, `joints`, `hardware`, `bridges`, `openings`, `geometry_details`, `input_records`, `analysis_segments`, `design_relations`, and `stocks`.
- All unmodeled/future JSON keys are captured in `extra_root_fields` / per-entity `extra_fields` and surfaced via `UNKNOWN_EXTRA_FIELD_PRESERVED` diagnostics.
- Preserves DASK `provenance` and `inputRecords` into M6.6 `PropertyProvenanceRecord` items (`Measured`, `Estimated`, `Assumed`, `Unknown`), explicitly marking unknown orthotropic/elastic properties as `Unknown` and unmeasured joint assumptions as `Assumed` without fabricating `E`, `G`, or `ν`.

---

## 3. Read-Only MCP Binary Drift Audit

Prior to M6.7.1 completion, a read-only audit resolved the discrepancy between the M6.7 Phase 0 observation (`28` tools) and the DASK workspace window (`29` tools):

- Neither workspace (`C:\Users\Berkay\Desktop\dask yarışma\.agents\mcp_config.json`, repo `.agents/mcp_config.json`) overrides `mcp_config.json`; `C:\Users\Berkay\.gemini\antigravity\mcp_config.json` was empty.
- Two separate `cemp-mcp.exe` processes were running simultaneously under separate Antigravity parent processes:
  - **PID 9700** (parent `34132`, CEMP window): `target/release/cemp-mcp.exe` (`12,055,040` bytes, `2026-11-13 22:27:13`) — lacks `cemp_structural_verify` (**28-tool pre-M6.6 binary**).
  - **PID 29584** (parent `33804`, DASK window): `target/m6.6-release/release/cemp-mcp.exe` (`13,819,392` bytes, `2026-11-13 23:19:31`) — contains `cemp_structural_verify` (**29-tool M6.6 binary**).
- Both processes and host MCP configurations were left untouched in compliance with safety rules.

---

## 4. Python Test Separation & 3-OS CI Integration

- Extracted the host-dependent RFEM check (`RfemHostIntegrationTests.test_live_rfem_diagnostic_environment`) into [test_rfem_integration.py](../../workers/rfem-python/tests/test_rfem_integration.py) (skipped automatically unless RFEM 6 is installed or `CEMP_RUN_LIVE_RFEM_TESTS=1` is set).
- Updated [test_worker.py](../../workers/rfem-python/tests/test_worker.py) with `_has_real_dlubal()`, `_ensure_dlubal_stubs()` (`_DynamicObjectType`), and `_make_tabular_frame` compatibility so all **55** offline protocol, unit normalization, quota, security, and mock solver/extraction tests execute cleanly in standard Python 3.12 without `dlubal.api` or `pandas`.
- Updated [.github/workflows/rust-ci.yml](../../.github/workflows/rust-ci.yml) to install Python 3.12 (`actions/setup-python@v5`) and run `python -m unittest discover -s workers/rfem-python/tests -p "test_worker.py" -v` across all 3 OS runners (`windows-latest`, `ubuntu-latest`, `macos-latest`).

---

## 5. Real DASK Workspace Conversion Inventory (Read-Only)

Observed locally against unmodified DASK workspace JSON files via `test_real_dask_workspace_models_r04_r02_panel_sim_when_present`:

| Model | Schema | Completeness | 1D Nodes / Lines / Members | Complete / Partial / Unsupported Entities | Provenance Records | Unsupported Notices |
|---|---|---|---|---|---|---|
| `PANEL-SIM_Model.json` | `V1_0` | `Partial` | `20` / `3` / `3` | `27` / `12` / `5` | `6` | `5` |
| `Ikili_Yarik_R02_Model.json` | `V1_2` | `Partial` | `3078` / `1207` / `1207` | `3145` / `1318` / `2296` | `2165` | `1066` |
| `Orgu_Avlu_R04_Model.json` | `V1_3` | `Partial` | `2758` / `1067` / `1067` | `2761` / `1282` / `2398` | `2261` | `252` |

Detail for `Orgu_Avlu_R04_Model.json`: `21` levels, `2758` nodes, `1067` rods, `16` wall panels, `56` gusset plates, `8` wall assemblies, `44` floor plates, `2258` joints, `16` hardware boxes, `3` bridge assemblies, `80` access openings, `110` stock items, `2` input records, `1` cross-section (`1` material `balsa`).

---

## 6. Verification Evidence & Known Limitations

### 6.1 Quality Gates (Pre-Commit Local Verification)
- `cargo fmt --check`, `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`: passed (0 warnings).
- `cargo test --workspace --all-targets`: **310/310** debug tests passed (0 failed, 0 skipped), including 19 `cemp-units` tests and 6 `cemp-dask` integration tests.
- `cargo test --workspace --release --target-dir target/m6.7.1-release`: **310/310** release tests + **1** `cemp-units` compile-fail doc-test (`311` total) passed cleanly (isolated `--target-dir` used so live `PID 9700` holding `target/release/cemp-mcp.exe` remained untouched).
- AutoCAD .NET (`Release`): `0 Warnings, 0 Errors`; **18/18** `Cemp.AutoCad.Tests` passed.
- Python 3.12 stdlib offline suite (`test_worker.py`): **55/55** passed (`0` skipped, `0` errors).
- RFEM 6.16 host Python suite (`workers/rfem-python/tests`): **56/56** passed (`0` skipped, `0` errors).
- `git diff --check`: passed (clean).
- 3-OS GitHub Actions CI (`windows-latest`, `ubuntu-latest`, `macos-latest`): verified post-push on commit.

### 6.2 Known Limitations Deferred to M6.7.2–M6.7.6
- 2D surfaces (`wallPanel`, `gusset`), composite assemblies (`wallAssemblies`, `floorPlates`), semi-rigid/nonlinear joint stiffness, orthotropic balsa constitutive properties, nodal masses, and dynamic modal/time-history (KYH1/KYH2) loads are preserved in `DaskIntermediateModel` and explicitly flagged as unsupported in `partial_structural_model` until M6.7.2–M6.7.5.
- DASK models missing `schemaVersion` (such as `Origami_R01_Model.json` where `schemaVersion: null`) are rejected fail-closed (`MissingSchemaVersion`).
- Real DASK workspace fixture tests in `dask_converter_tests.rs` skip automatically on external CI runners when `C:\Users\Berkay\Desktop\dask yarışma` is absent.

