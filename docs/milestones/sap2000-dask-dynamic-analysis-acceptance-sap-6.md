# Milestone SAP-6 Acceptance Record — DASK Dynamic Analysis Readiness (`KYH1`/`KYH2` Time-History & KPI Pipeline)

- **Milestone:** `SAP-6` — DASK Dynamic Analysis Readiness (`KYH1`/`KYH2` Time-History & KPI Pipeline)
- **Status:** `IMPLEMENTED_AND_VERIFIED`
- **Date:** `2026-11-22`
- **Branch:** `main`
- **Roadmap Reference:** [`docs/architecture/sap2000-integration-roadmap.md`](../architecture/sap2000-integration-roadmap.md)

---

## 1. Scope Implemented

### 1.1 .NET 10 STA OAPI Worker Enhancements
- [`workers/sap2000-dotnet/src/Cemp.Sap2000.Contracts/Sap2000Contracts.cs`](../../workers/sap2000-dotnet/src/Cemp.Sap2000.Contracts/Sap2000Contracts.cs):
  - Added `TargetGroup` filtering parameter on `Sap2000ResultsExtractRequest`, `Sap2000RawJointAccAbsRowDto` (`JointAccAbsRows`) on `Sap2000ResultsExtractResponse`, and typed `CapModelApply` / `Sap2000ModelBuildSpecDto` DTOs (`BuildThFunc`, `BuildModalCase`, `BuildThCase`, `BuildNodalForce`, `BuildGroupAssign`) needed for scratch dynamic benchmark and DASK tower materialization.
- [`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ResultsExtractor.cs`](../../workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ResultsExtractor.cs):
  - Configured `Results.Setup.SetOptionDirectHist(2)` and `SetOptionModalHist(2)` (`Step-by-Step` output).
  - Implemented `ExtractJointAccAbs` via `Results.JointAccAbs` for total/absolute roof acceleration extraction (`U1..U3`, `R1..R3`).
  - Applied `TargetGroup` (`eItemTypeElm.GroupElm = 2`) uniformly across `JointDispl`, `JointAccAbs`, `JointReact`, `FrameForce`, `AreaForceShell`, and `ModeShape`, preventing OOM SafeArray blowups on multi-thousand-member models during step-by-step TH extraction while preserving `BaseReact` global summary.
- [`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ModelBuilder.cs`](../../workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ModelBuilder.cs):
  - Added deterministic SI (`eUnits.N_m_C = 10`) scratch `.sdb` builder (`SetMergeTol(1e-4)`, `PropMaterial` isotropic & orthotropic, `PropFrame.SetGeneral`, `PropArea.SetShell_1`, `PointObj.{AddCartesian,SetRestraint,SetSpring,SetMass}`, `FrameObj.{AddByPoint,SetReleases,SetLocalAxes}`, `AreaObj.{AddByPoint,SetLocalAxes}`, `GroupDef.SetGroup` + `PointObj.SetGroupAssign`, `LoadPatterns`, `SourceMass`, `ModalEigen`, `cFunctionTH.SetUser`, `ModHistLinear`/`DirHistLinear`, `RespCombo.SetCaseList`).
  - Uses explicit `jointNameMap` tracking and `MergeOff = true` (paired with `SetMergeTol`) to prevent accidental distortion of closely spaced balsa joints.
- [`workers/sap2000-dotnet/src/Cemp.Sap2000.Worker/Program.cs`](../../workers/sap2000-dotnet/src/Cemp.Sap2000.Worker/Program.cs):
  - Isolated Win32 `STD_OUTPUT_HANDLE` on Windows using `GetStdHandle`/`DuplicateHandle(bInheritHandle: false)`/`SetStdHandle` + `Console.SetOut(Console.Error)` before launching COM `SAP2000.exe` subprocesses (`sapfire.exe`), eliminating child-process stdout pollution on the IPC JSONL pipe.
- [`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000Session.cs`](../../workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000Session.cs) & [`Sap2000WorkerEngine.cs`](../../workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000WorkerEngine.cs):
  - Wired `cemp.sap2000.model.apply.v1` and mock `JointAccAbsRows` support.

### 1.2 Rust Domain Mapping, Benchmarks & E2E Pipeline
- [`crates/cemp-structural/src/sap2000_extensions.rs`](../../crates/cemp-structural/src/sap2000_extensions.rs) & [`crates/cemp-structural/src/lib.rs`](../../crates/cemp-structural/src/lib.rs):
  - Mapped `JointDispl` + `JointAccAbs` step-by-step rows (`step_type` `"Time"` / `"StepByStep"`, skipping modal `"Mode"` rows) into `StructuralTimeHistoryResultSet` inside `StructuralDynamicResultBundle`.
  - Fixed `StructuralNodalSupport.node_ids` support resolution alongside `n.support_id`, and tightened orthotropic compliance Poisson defaults (`0.02` fallback when `nu13`/`nu23` are `None` for strongly anisotropic wood/balsa).
  - Implemented `build_sap2000_model_build_spec(&ExtendedStructuralModel, extra_groups)` converting typed SI structural models (including `STANDARD_GRAVITY_M_S2 = 9.80665` time histories) into worker specs.
- [`crates/cemp-structural/tests/sap2000_benchmarks_test.rs`](../../crates/cemp-structural/tests/sap2000_benchmarks_test.rs):
  - Added benchmark `b6_sdof_time_history_duhamel_and_joint_acc_abs` verifying analytical Newmark-Beta/Duhamel parity for displacement and absolute acceleration.
- [`apps/cemp-mcp/src/workers/sap2000.rs`](../../apps/cemp-mcp/src/workers/sap2000.rs) & [`apps/cemp-mcp/src/workflows/sap2000.rs`](../../apps/cemp-mcp/src/workflows/sap2000.rs):
  - Added `CAP_SAP2000_MODEL_APPLY`, `target_group` parameter on `Sap2000ResultsExtractParams`, and `build_sap2000_scratch_model_with_slot`.
- [`apps/cemp-mcp/tests/dask_sap2000_e2e_test.rs`](../../apps/cemp-mcp/tests/dask_sap2000_e2e_test.rs):
  - Added offline E2E gate test `sap6_offline_dask_th_kpi_and_placeholder_blocks_level7` verifying time-history KPI extraction and fail-closed blocking of `VerificationLevel::EngineeringChecked` when placeholder accelerograms (`KYH*_UNMEASURED_PLACEHOLDER`) or unmeasured balsa properties exist.
  - Added live 3-part Windows E2E test `sap6_live_windows_b6_sdof_th_and_orgu_avlu_r05_e2e`.

---

## 2. Verification Evidence

### 2.1 Live Windows SAP2000 E2E Verification (`dask_sap2000_e2e_test`)
- Command: `cargo test -p cemp-mcp --test dask_sap2000_e2e_test -- --include-ignored --test-threads=1 --nocapture`
- Result: **2 passed, 0 failed** (`175.75s`)
  1. **Part 1 — Analytical `B6` SDOF Time-History (live SAP2000 v26.2.0.3006):**
     - `f1 = 2.0000 Hz`
     - `u_sap = 0.122655 m` vs Newmark-Beta reference `0.122615 m` (relative error **`0.033% <= 1.5%`**)
     - `a_abs_sap = 19.3827 m/s²` vs reference `19.3747 m/s²` (relative error **`0.041% <= 1.5%`**)
  2. **Part 2 — Connected 3D DASK Balsa Frame + Orthotropic Shell Tower (`MODAL` + `TH-KYH1` + `TH-KYH2` + `DASK_ROOF_MONITOR` + `cemp.analysis.provenance.v2`):**
     - `modes = 12`, `f1 = 0.9859 Hz`, `th_sets = 2`
     - `TH-KYH1` (`GlobalX`): roof `u_x,max = 0.012079 m`, roof `a_abs,x,max = 4.2384 m/s²`
     - `TH-KYH2` (`GlobalY`): roof `u_y,max = 0.024790 m`, roof `a_abs,y,max = 3.6501 m/s²`
     - Provenance sealed into `manifest.json` (`status = PROVENANCE_SEALED`)
  3. **Part 3 — Read-Only `Orgu_Avlu_R05_ExtendedModel.json` Live Audit & Non-Mutation Proof:**
     - Isolated build (`2,758` nodes, `1,067` balsa members, `116` orthotropic surfaces, `52` base supports, `288` nodal masses), `analysis_preview`, and live `MODAL-DASK-EIGEN` run succeeded (`is_locked == true`).
     - Honest engineering detection: `Orgu_Avlu_R05_ExtendedModel.json` preserves `3–12 mm` physical CAD clearances between sticks, gusset plates, wall panels, and slabs across `777` uncoupled components without rigid-link couplers; SAP2000 reported rigid-body mechanism mode `f1 = -0.004839338417032313 Hz` and CEMP's `StructuralDynamicResultBundle` validation fail-closed rejected negative frequency rather than emitting invalid KPIs.
     - Verified byte-for-byte SHA-256 invariance of original `C:\Users\Berkay\Desktop\dask yarışma\03_Denemeler\10_Orgu_Avlu\R05\RFEM6_Paket\Orgu_Avlu_R05_ExtendedModel.json`.

### 2.2 Workspace Quality Gates
- `dotnet build workers/sap2000-dotnet/Cemp.Sap2000.sln -c Release`: **0 warnings, 0 errors**
- `dotnet run --project workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Cemp.Sap2000.Tests.csproj -c Release`: **10/10 passed**
- `cargo fmt --check`: **Passed**
- `cargo check --workspace --all-targets`: **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings`: **Passed**
- `cargo test --workspace --all-targets`: **Passed** (all non-ignored workspace tests, including `sap2000_benchmarks_test` 6/6 and `sap6_offline_dask_th_kpi_and_placeholder_blocks_level7`)
- `cargo test --workspace --release --target-dir target/release-verify`: **Passed**
- `git diff --check`: **Clean**

---

## 3. Known Limitations
- Public MCP tools `cemp_sap2000_model_preview` and `cemp_sap2000_model_apply` with HMAC single-use approval tokens and closed-loop readback verification arrive in `SAP-7`.
- Nonlinear TH (`DirHistNonlinear`) and Response Spectrum (`FuncRS` / `LoadCases.ResponseSpectrum`) arrive in `SAP-8`.
- Calibrated DASK competition runs on `Orgu_Avlu_*` require explicit rigid links or coupled joint topology across the physical `3–12 mm` gusset/member clearances before modal/time-history KPI extraction passes Level 7 (alongside lab coupon properties replacing `PROVISIONAL_UNMEASURED_ORTHOTROPIC` and real `KYH1`/`KYH2` records).
