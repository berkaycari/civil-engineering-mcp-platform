# Milestone SAP-7 Acceptance Record — Controlled Model Creation & Bounded Mutation (`ExtendedStructuralModel -> .sdb`)

- **Milestone:** `SAP-7` — Controlled Model Creation & Bounded Mutation (`ExtendedStructuralModel -> .sdb`)
- **Status:** `IMPLEMENTED_AND_VERIFIED`
- **Date:** `2026-11-22`
- **Branch:** `main`
- **Roadmap Reference:** [`docs/architecture/sap2000-integration-roadmap.md`](../architecture/sap2000-integration-roadmap.md)

---

## 1. Scope Implemented

### 1.1 MCP Workflow Preview, Approval, Backup/Rollback & Readback Diff
- [`apps/cemp-mcp/src/workflows/sap2000.rs`](../../apps/cemp-mcp/src/workflows/sap2000.rs):
  - Added `Sap2000ModelPreviewParams`, `Sap2000ModelApplyParams`, `load_and_build_sap2000_model_plan`, `handle_sap2000_model_preview_with_slot`, and `handle_sap2000_model_apply_with_slot`.
  - Enforces strict `.sdb` file extension, workspace containment via `cemp_project::manifest::resolve_safe_workspace_path` (even in mock mode), `ExtendedStructuralModel::validate()`, `build_sap2000_model_build_spec`, and `merge_tol_m` safety bound `(0, 1e-4] m`.
  - Issues single-use HMAC-SHA256 tokens bound to `plan_hash` (domain `"cemp.sap2000.model.apply.v1"`) via `SignedApprovalToken::issue` and consumes them atomically via `SignedApprovalToken::verify_and_consume`.
  - Enforces fail-closed `overwrite=false` guard against pre-existing `.sdb` files, creates pre-apply sibling backup (`*.pre_apply_<uuid>.sdb.bak`) on overwrite, restores backup (or cleans newly created `.sdb`) automatically on worker failure or readback mismatch.
  - Performs closed-loop live readback inspection (`CAP_SAP2000_MODEL_INSPECT` in `n_meter_c`, `include_model_data: true`), verifying exact joint/frame/area counts and per-joint Euclidean coordinate drift `<= readback_tolerance_m` (`1e-6 m` default) and computing deterministic `readback_hash`.

### 1.2 MCP Tool Registration & Catalog Parity (`82 -> 84` Tools)
- [`apps/cemp-mcp/src/lib.rs`](../../apps/cemp-mcp/src/lib.rs): Registered `#[tool]` handlers `cemp_sap2000_model_preview` and `cemp_sap2000_model_apply`.
- [`apps/cemp-mcp/src/catalog.rs`](../../apps/cemp-mcp/src/catalog.rs): Added both `ToolSpecSeed` entries under `McpProfile::Sap2000` (bringing `McpProfile::Sap2000` to all `10` tools and the total platform catalog to `84` tools; updated static catalog parity count assertions across [`catalog_discovery_profiles_test.rs`](../../apps/cemp-mcp/tests/catalog_discovery_profiles_test.rs), [`autocad_mcp_tests.rs`](../../apps/cemp-mcp/tests/autocad_mcp_tests.rs), [`dask_e2e_workflow_tests.rs`](../../apps/cemp-mcp/tests/dask_e2e_workflow_tests.rs), [`primavera_mcp_e2e_stdio_test.rs`](../../apps/cemp-mcp/tests/primavera_mcp_e2e_stdio_test.rs), and [`stdio_handshake_test.rs`](../../apps/cemp-mcp/tests/stdio_handshake_test.rs)).

---

## 2. Verification Evidence

### 2.1 Offline Security & Contract Tests (`sap2000_model_mutation_test`)
- `sap7_preview_requires_approval_and_rejects_tamper_and_nonce_replay`: **Passed** (`approved=false` blocked, tampered model coordinate invalidated `plan_hash`, valid apply consumed nonce, token replay rejected).
- `sap7_rejects_path_escape_non_sdb_and_overwrite_guard`: **Passed** (`../escape.sdb`, `not_a_model.txt`, and existing `.sdb` with `overwrite=false` rejected fail-closed).

### 2.2 Live Windows SAP2000 Readback Roundtrip (`sap2000_model_mutation_test`)
- Command: `cargo test -p cemp-mcp --test sap2000_model_mutation_test -- --include-ignored --test-threads=1 --nocapture`
- Result: **3 passed, 0 failed** (`166.44s`)
  1. **`PORTAL-M63` creation + closed-loop readback + overwrite-with-backup:**
     - Initial create: `readback_status = VERIFIED_MATCH`, `joints_written = 4`, `frames_written = 3`, `max_coord_error_m = 0.000e0 m`, `readback_hash = 5eb532acbc8b6e9ff386f69533c6afdd81b437b740b23b8808bf2e19253a5a0b`, `backup_taken = false`.
     - Overwrite (`overwrite=true` on existing `.sdb`): `readback_status = VERIFIED_MATCH`, `backup_taken = true`.
  2. **Read-only `Orgu_Avlu_R05_ExtendedModel.json` full roundtrip readback:**
     - `readback_status = VERIFIED_MATCH`, `joints_written = 2758`, `frames_written = 1067`, `areas_written = 116`, `max_coord_error_m = 0.000e0 m`, `readback_hash = 024719af091bbee1d2fe88cd2110f9ce632a8656c898ca6c79a76431c899a94e`.
     - Verified original `C:\Users\Berkay\Desktop\dask yarışma\03_Denemeler\10_Orgu_Avlu\R05\RFEM6_Paket\Orgu_Avlu_R05_ExtendedModel.json` SHA-256 unchanged.

### 2.3 Workspace Quality Gates
- `cargo fmt --check`: **Passed**
- `cargo check --workspace --all-targets`: **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings`: **Passed**
- `cargo test --workspace --all-targets`: **Passed** (all non-ignored workspace tests green across `84` catalog tools)
- `cargo test --workspace --release --target-dir target/release-verify`: **Passed**
- `dotnet build workers/sap2000-dotnet/Cemp.Sap2000.sln -c Release` & `dotnet run --project workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Cemp.Sap2000.Tests.csproj -c Release`: **10/10 passed, 0 warnings, 0 errors**
- `git diff --check`: **Clean**

---

## 3. Known Limitations
- Response Spectrum (`FuncRS` / `LoadCases.ResponseSpectrum`), binary staging (`install-cemp-bin.ps1`), compatibility matrix documentation, and production hardening tests arrive in `SAP-8`.
