# CSI SAP2000 Compatibility Matrix & Production Hardening Baseline

- **Document:** `sap2000-compatibility-matrix.md`
- **Status:** `VERIFIED` (`SAP-0` through `SAP-8`)
- **Date:** `2026-11-22`

---

## 1. Verified Host & API Baseline

- **SAP2000 Product Version:** `v26.2.0.3006` (`SAP2000.exe`, Windows x64)
- **CSI OAPI Version:** `2.006` (`GetOAPIVersionNumber()` via `SAP2000v1.Helper`)
- **Primary COM Interop Assembly:** `D:\SAP2000v1.dll` (`2.6.0.0`, dynamic runtime loading via `Sap2000AssemblyLoader` — zero compile-time hard COM dependency)
- **Worker Runtime:** `.NET 10` (`net10.0`, x64) dedicated STA COM dispatcher (`StaDispatcher`)
- **Remote / Cloud API Policy:** Disabled in CSI SAP2000 v26+ (`IsRemoteApiDisabledInV26 = true`); CEMP strictly uses local Windows x64 STA COM (`CempLaunchedOwned` for scratch mutation/solve/extract, `AttachedUserOwned` strictly read-only without ever calling `ApplicationExit()`).

### Compatibility Evaluation Statuses (`Sap2000CompatibilityPolicy`)
- `VERIFIED`: Windows x64 + `SAP2000 26.2.*` + `OAPI >= 2.006`.
- `SUPPORTED`: Windows x64 + `SAP2000 26.*` (untested minor build) + `OAPI >= 2.006`.
- `UNVERIFIED`: `OAPI >= 2.006` with unverified product prefix.
- `UNSUPPORTED`: Non-Windows host, non-x64 architecture, or `OAPI < 2.006`.
- `BLOCKED`: Missing COM ProgID `CSI.SAP2000.API.SapObject` or uninstalled `SAP2000.exe`.

---

## 2. License Tier (`ProgramLevel`) Feature Matrix

Checked fail-closed by `Sap2000CompatibilityPolicy.SupportsNonlinearAnalysis(programLevel)`:

- **Basic / Plus:** Linear Static, Eigen/Ritz Modal, Linear Response Spectrum (`FuncRS` + `LoadCases.ResponseSpectrum`), Linear Modal Time-History (`ModHistLinear`), Linear Direct Integration TH (`DirHistLinear`). Nonlinear static / nonlinear direct-integration TH blocked (`false`).
- **Advanced / Ultimate:** All Basic/Plus capabilities plus Nonlinear Static / P-Delta and Nonlinear Direct Time-History unlocked (`true` when returned by `cOAPI.SapModel.GetProgramInfo()` / `ProgramLevel`).

---

## 3. MCP Tool Suite (`McpProfile::Sap2000` — 10 Tools)

1. `cemp_sap2000_health` (`ReadOnly`): COM ProgID probe, OAPI version verification, optional read-only ROT attach.
2. `cemp_sap2000_model_inspect` (`ReadOnly`): Safe model open/attach, unit-preset conversion (`N_m_C` / `kN_m_C`, all 16 CSI `eUnits`), raw geometry/properties/cases snapshot, `DatabaseTables` cross-check, `ExtendedStructuralModel` mapping.
3. `cemp_sap2000_model_preview` (`ReadOnly`): Validates `ExtendedStructuralModel` -> `Sap2000ModelBuildSpec`, enforces `merge_tol_m <= 1e-4 m`, checks `.sdb` path containment & `overwrite` guard, issues single-use HMAC token.
4. `cemp_sap2000_model_apply` (`ApprovedMutation`): Consumes single-use HMAC nonce, takes pre-apply backup on overwrite, creates/populates `.sdb` via STA OAPI, performs closed-loop readback verification (`<= 1e-6 m` coordinate drift) with automatic rollback on mismatch.
5. `cemp_sap2000_analysis_preview` (`ReadOnly`): Inspects lock state & run flags, computes `.sdb` SHA-256 + `analysis_plan_hash`, issues single-use HMAC analysis approval token.
6. `cemp_sap2000_analysis_run` (`ApprovedAnalysis`): Consumes HMAC nonce, records non-idempotent operation in `Sap2000AnalysisLedger`, enforces `CempLaunchedOwned` scratch ownership, executes `RunAnalysis()`, verifies `GetCaseStatus() == 4` (`Finished`) and `GetModelIsLocked() == true`.
7. `cemp_sap2000_analysis_reconcile` (`ReadOnly`): Reconciles lock state & case statuses after interrupted/timed-out runs and clears `ReconciliationRequiredBeforeRetry`.
8. `cemp_sap2000_results_preview` (`ReadOnly`): Inspects finished cases/combos and `.sdb` lock/hash before extraction.
9. `cemp_sap2000_results_extract` (`ReadOnly`): Extracts `JointDispl`, `JointAccAbs`, `JointReact`, `BaseReact`, `FrameForce`, `AreaForceShell`, `ModalPeriod`, `ModalParticipatingMassRatios`, `ModeShape` in locked `UnitPreset`, maps to SI `StructuralResultBundle` & `StructuralDynamicResultBundle` with `GroupElm` scoping and `DatabaseTables` cross-check.
10. `cemp_sap2000_analysis_provenance` (`ReadOnly`): Verifies bundle canonical SHA-256 and seals `cemp.analysis.provenance.v2` record into `manifest.json`.

---

## 4. Production Hardening & Packaging Controls

- **Win32 `STD_OUTPUT_HANDLE` Isolation (`Program.cs`):** Duplicates IPC stdout handle (`bInheritHandle = false`) and rebinds Win32 `STD_OUTPUT_HANDLE` -> `STD_ERROR_HANDLE` before spawning `SAP2000.exe` / `sapfire.exe`, guaranteeing child solver stdout output never corrupts JSONL frames.
- **Large-Model Memory & Transport:** Group-scoped queries (`TargetGroup` -> `eItemTypeElm.GroupElm = 2`) keep `JointDispl` / `JointAccAbs` / `FrameForce` / `AreaForceShell` extraction bounded for multi-thousand-member models, while `cemp.worker.ipc` v1.1 `ArtifactTransport` automatically offloads large JSON payloads with SHA-256 integrity checks.
- **Binary Staging (`scripts/install-cemp-bin.ps1`):** Stages `bin/cemp-mcp.exe` (built via `--target-dir target/dist-stage`) alongside `bin/sap2000-worker/Cemp.Sap2000.Worker.exe` (resolved automatically by `locate_sap2000_worker_exe()`). Always use `--target-dir target/release-verify` when running `cargo test --release` alongside an active MCP host lock.
