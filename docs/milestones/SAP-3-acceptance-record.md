# Milestone SAP-3 Acceptance Record — Analysis Lifecycle, Previews & Reconciliation

- **Milestone:** `SAP-3` (from [sap2000-integration-roadmap.md](../architecture/sap2000-integration-roadmap.md))
- **Status:** `IMPLEMENTED_AND_VERIFIED`
- **Date:** 2026-11-22
- **Branch:** `main`
- **Parent Commit:** `2af825c476f428a4628822446514baf28372edd9` (`SAP-2`)

---

## 1. Scope & Implemented Deliverables

1. **Controlled C# Solver Runner, Previewer & Reconciler (`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000AnalysisRunner.cs`):**
   - Executes strictly on the persistent STA COM thread inside `StaComSap2000Session.ExecuteWithModelSessionOnSta` (stripping Windows `\\?\` extended path prefixes so `SAP2000.exe` associates solver result files alongside the `.sdb`).
   - **Preview (`cemp.sap2000.analysis.preview.v1`, `dry_run=true`):** Validates every requested target load case exists via `LoadCases.GetNameList`, reads `GetModelIsLocked()`, `Analyze.GetSolverOption_3`, `Analyze.GetRunCaseFlag`, and `Analyze.GetCaseStatus`, and verifies `sdb_sha256_before == sdb_sha256_after`. Never calls `RunAnalysis()` or `File.Save()`.
   - **Run (`cemp.sap2000.analysis.run.v1`, `dry_run=false`):** Enforces `CempLaunchedOwned` scratch ownership, checks/handles `GetModelIsLocked()` (`allow_unlock_before_run`), sets run flags via `Analyze.SetRunCaseFlag`, saves the scratch `.sdb` via `File.Save` before solving, executes `Analyze.RunAnalysis()`, asserts `GetCaseStatus == 4 (Finished)` for every target case, asserts `GetModelIsLocked() == true`, saves the solved `.sdb`, and records `sdb_sha256_before` / `sdb_sha256_after`.
   - **Reconcile (`cemp.sap2000.analysis.reconcile.v1`):** Read-only inspection of `GetModelIsLocked()` and `Analyze.GetCaseStatus` without re-running the solver.

2. **HMAC Preview Tokens & Non-Idempotent Reconciliation Ledger (`apps/cemp-mcp/src/workers/sap2000.rs`, `apps/cemp-mcp/src/workflows/sap2000.rs`):**
   - Removed `dry_run: false` bypass from `cemp_sap2000_analysis_preview`; preview always runs read-only and issues a single-use `cemp_project::security::SignedApprovalToken` bound to `analysis_plan_hash = sha256(model_file + sdb_sha256_before + sorted_load_cases)`.
   - `cemp_sap2000_analysis_run` requires `approved: true`, verifies and atomically consumes the single-use nonce via `SignedApprovalToken::verify_and_consume`, enforces `Sap2000AnalysisLedger` (`.cemp/sap2000_analysis_ledger.json` with `acquire_advisory_lock` + `write_file_atomically`), supports configurable `timeout_ms` (`10_000..=1_800_000`), and emits `cemp_structural::SolverExecutionEvidence`.
   - `cemp_sap2000_analysis_reconcile` inspects the `.sdb` read-only and clears `RECONCILIATION_REQUIRED` in `Sap2000AnalysisLedger`.

3. **MCP Tool & Catalog Registration (`apps/cemp-mcp/src/lib.rs`, `apps/cemp-mcp/src/catalog.rs`):**
   - Registered `cemp_sap2000_analysis_run` (`ToolRiskClass::ApprovedAnalysis`, `requires_approval: true`, `requires_preview_token: true`) and `cemp_sap2000_analysis_reconcile` (`ToolRiskClass::ReadOnly`).

---

## 2. Verification & Runtime Evidence

### Automated Workspace Gates
- `dotnet build workers/sap2000-dotnet/Cemp.Sap2000.sln -c Release`: Passed (`0` warnings, `0` errors).
- `dotnet run --project workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Cemp.Sap2000.Tests.csproj -c Release`: Passed (`Cemp.Sap2000.Tests: all 10 tests passed.`).
- `cargo fmt --check`, `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`: Passed.
- `cargo test --workspace --all-targets` & `cargo test --workspace --release --target-dir target/release-verify`: Passed (including `sap3_hmac_token_replay_tamper_and_reconciliation_ledger_test` covering unapproved rejection, tampered load-case rejection, simulated timeout -> `RECONCILIATION_REQUIRED` retry block, nonce replay rejection, and recovery via `cemp_sap2000_analysis_reconcile`).
- `git diff --check`: Passed.

### Live OAPI Solver Verification (`sap3_live_scratch_solve_and_reconcile`)
Executed on an isolated temporary copy of `D:\Verification\Analysis Examples\Example 1-001.sdb` (`SAP2000 26.2.0.3006`, `OAPI 2.006`):
- `cemp_sap2000_analysis_preview` (`load_cases=["1"]`): `analysis_status: "preview_ready"`, `sdb_sha256_before == sdb_sha256_after`, issued single-use `approval_token`.
- `cemp_sap2000_analysis_run` (`load_cases=["1"]`): `analysis_status: "completed"`, `is_locked: true`, `case_statuses` verified `status_code: 4 (Finished)`, `solver_execution_evidence.is_fake_solver: false`, `solver_execution_evidence.has_results: true`, `sdb_sha256_before != sdb_sha256_after`.
- `cemp_sap2000_analysis_reconcile`: `is_locked: true`, `all_target_cases_finished: true`, `reconciled_outcome: "COMPLETED_VERIFIED"`.
- User's pre-existing `SAP2000.exe` (`PID 29480`) remained untouched and zero extra `SAP2000.exe` processes remained.

---

## 3. Known Limitations & Notes for Downstream Milestones

- Result extraction (`cemp_sap2000_results_extract`), SI `StructuralResultBundle` normalization, and `AnalysisProvenanceRecord` v2 registration remain gated until `SAP-4`.
