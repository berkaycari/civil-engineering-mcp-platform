# Milestone SAP-5 Acceptance Record — Engineering Verification & RFEM Cross-Solver Benchmarking

- **Milestone:** `SAP-5` — Engineering Verification & RFEM Cross-Solver Benchmarking
- **Status:** `IMPLEMENTED_AND_VERIFIED`
- **Date:** `2026-11-22`
- **Branch:** `main`
- **Roadmap Reference:** [`docs/architecture/sap2000-integration-roadmap.md`](../architecture/sap2000-integration-roadmap.md)

---

## 1. Scope Implemented

### 1.1 Analytical Benchmark Suite (`B1`–`B5`) & Negative / Gating Tests
- Added [`crates/cemp-structural/tests/sap2000_benchmarks_test.rs`](../../crates/cemp-structural/tests/sap2000_benchmarks_test.rs):
  - **`B1` (Simply Supported Beam):** `L = 6.0 m`, `E = 210 GPa`, `IPE300`, `w = -10.0 kN/m` -> validates `R_z1 = R_z2 = +30.0 kN` (`ReactionOnStructure`), `M_max = 45.0 kNm`, Euler-Bernoulli mid-span deflection, `CHK-10` global equilibrium, and Level 7 `EngineeringChecked` promotion with real solver evidence + approved `HumanEngineeringReview`.
  - **`B2` (Cantilever Beam + Negative & Security Gating):** `L = 4.0 m`, tip `Fz = -20.0 kN` -> validates `R_z = +20.0 kN`, `M_y(0) = -80.0 kNm`, tip deflection & rotation, Level 7 promotion when approved, **hard Level 7 blocking** when `HumanEngineeringReview.approved == false` (`GateStatus::Blocked`), **hard Level 7 failure** when `is_fake_solver == true` / `MOCK_COMPLETED` (`GateStatus::Failed`), and **negative equilibrium tamper failure** (`CHK-10-SOLVER-AND-RESULTS` `CheckStatus::Fail`).
  - **`B3` (`PORTAL-M63` Cross-Solver Parity):** Matches `create_benchmark_portal_frame()` geometry/sections/hinges from `apps/cemp-mcp/src/workflows/rfem.rs`, validates base shear & vertical equilibrium (`<= 0.1%`), RFEM 6 vs SAP2000 drift parity (`<= 1.0%`), and Level 7 promotion.
  - **`B4` (Simply Supported Square Plate — Navier Thin Kirchhoff Shell):** `4.0 × 4.0 m`, `t = 0.20 m`, `E = 30 GPa`, `nu = 0.2`, `q = -10.0 kN/m²` -> validates Navier thin-plate center deflection (`<= 2.0%`), total vertical reaction (`160.0 kN`), and `verify_extended_structural_engineering` Level 7 promotion.
  - **`B5` (2-DOF Modal Shear Frame):** Validates exact closed-form eigenvalues `f1`, `f2` (`<= 0.5%`), `f = 1/T` consistency, and cumulative modal mass participation (`sum_ux >= 0.999`) via `map_sap2000_results_to_bundles`.

### 1.2 Live & Offline MCP End-to-End Verification (`cemp_structural_verify`)
- Added [`apps/cemp-mcp/tests/sap2000_live_benchmarks_test.rs`](../../apps/cemp-mcp/tests/sap2000_live_benchmarks_test.rs):
  - `sap5_offline_mock_extract_provenance_and_verify_blocks_level7`: Runs `handle_sap2000_model_inspect_with_slot` -> `handle_sap2000_results_extract_with_slot` -> `handle_sap2000_analysis_provenance` -> `run_structural_verification_workflow` (`cemp_structural_verify`) and proves mock solver outputs (`is_fake_solver = true`) are permanently blocked from `VerificationLevel::EngineeringChecked`.
  - `sap5_live_windows_benchmark_b_suite_and_verify` (`#[ignore]`): Executes isolated live SAP2000 v26.2.0.3006 workflows on CSI verification examples `D:\Verification\Analysis Examples\Example 1-001.sdb` (3-member frame) and `Example 2-001-thin.sdb` (thin Kirchhoff shell) in scratch workspaces, verifying `DatabaseTables` cross-check (`matches_within_tolerance == true`), `AnalysisProvenanceRecord` v2 sealing into `manifest.json`, and `HumanEngineeringReview.approved == false` Level 7 blocking.

### 1.3 Cross-Crate Engineering Fixes Discovered During Benchmark Verification
- [`crates/cemp-structural/src/sap2000_extensions.rs`](../../crates/cemp-structural/src/sap2000_extensions.rs):
  - Preserved `tag: None` on static `StructuralSupportReaction` rows (matching `CHK-10` filter `r.tag.is_none()` while retaining `reaction_convention: SupportReactionConvention::ReactionOnStructure` on `Sap2000MappedResults`).
  - Classified SAP2000 frame members into `MemberType::Column` / `Beam` / `Truss` from `frame_type` and joint geometry instead of hardcoding `MemberType::Other` (which blocked `CHK-12`).
  - Computed `Sap2000MappedResults::result_bundle_sha256` using `StructuralResultBundle::canonical_sha256()` so `cemp_sap2000_results_extract`, `cemp_sap2000_analysis_provenance`, and `cemp_structural_verify` agree on the exact canonical bundle hash.
- [`apps/cemp-mcp/src/workflows/sap2000.rs`](../../apps/cemp-mcp/src/workflows/sap2000.rs):
  - Updated `handle_sap2000_analysis_provenance` to verify `parsed_bundle.canonical_sha256()`, `manifest.canonical_manifest_sha256()`, and `"N*m"` SI moment units, and updated `handle_sap2000_results_extract_with_slot` to return the canonical SHA-256 of the persisted bundle.
- [`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000Session.cs`](../../workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000Session.cs), [`Sap2000AnalysisRunner.cs`](../../workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000AnalysisRunner.cs), [`Sap2000ResultsExtractor.cs`](../../workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ResultsExtractor.cs):
  - Reused the persistent `CempLaunchedOwned` COM session on the STA thread across `inspect`/`preview`/`run`/`extract` (closing only in `Dispose()`).
  - Used in-place `File.Save("")` after `RunAnalysis()` so SAP2000 does not unlock the solved model via `Save(fullModelPath)`.
  - Queried OAPI results with `"ALL"` and `eItemTypeElm.GroupElm (2)` across `JointDispl`, `JointReact`, `FrameForce`, `AreaForceShell`, and `ModeShape`.

---

## 2. Verification Evidence

### 2.1 Live Windows SAP2000 Benchmarks
- Command: `cargo test -p cemp-mcp --test sap2000_live_benchmarks_test -- --ignored --nocapture`
- Result: **1 passed, 0 failed** (`118.44s`) covering live `Example 1-001.sdb` (load case `"1"`) and `Example 2-001-thin.sdb` (load case `"PLBEND"`, OAPI `2.006`, SAP2000 `v26.2.0.3006`, `DatabaseTables` cross-check `matches_within_tolerance: true`, `max_abs_diff = 0`, `PROVENANCE_SEALED`, `GateStatus::Failed` without approved review / full model completeness).

### 2.2 Workspace Quality Gates
- `cargo fmt --check`: Passed
- `cargo check --workspace --all-targets`: Passed
- `cargo clippy --workspace --all-targets -- -D warnings`: Passed
- `cargo test --workspace --all-targets`: Passed (all non-ignored workspace tests, including `sap2000_benchmarks_test` 5/5 and `sap2000_live_benchmarks_test` offline 1/1)
- `cargo test --workspace --release --target-dir target/release-verify`: Passed (isolated `--target-dir` used because `target/release/cemp-mcp.exe` is locked by the running MCP host)
- `dotnet build workers/sap2000-dotnet/Cemp.Sap2000.sln -c Release` & `dotnet run --project workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Cemp.Sap2000.Tests.csproj -c Release`: Passed
- `git diff --check`: Clean
