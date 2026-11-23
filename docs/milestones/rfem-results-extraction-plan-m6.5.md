# M6.5 — Results Extraction, Engineering Tables & Workflow Verification Plan

**Status:** Offline Implementation Complete — Live Extraction Pending Operator Authorization  
**Branch:** `main`  
**Canonical Solved RFEM Model:** `CEMP_SCRATCH_M63_20261112`  
**Canonical RFEM ModelId GUID:** `4f97ca73-98b6-409e-a469-ae86570b3868`  
**Saved RFEM Project File:** `CEMP_SCRATCH_M63_20261112.rf6`

---

## 1. Scope Implemented Offline

M6.5 builds the deterministic, dimension-safe results extraction pipeline from RFEM 6.16 (`dlubal.api 2.16.6.370`) into CEMP domain DTOs, `EngineeringTable` artifacts, and verified persistent storage without invoking `calculate_all()` or `calculate_specific()`:

1. **Units (`crates/cemp-units`):**
   - Added `Dimension::Angle`, `AngleDimension`, units `rad` (`Radian`), `mrad` (`Milliradian`), `deg` (`Degree`), and typed constructors (`AngleRad`, `AngleMrad`, `AngleDeg`, `Angle`).
   - Extended `EngineeringUnit` with `Nm` (`"N·m"`), `KNm` (`"kN·m"`), `Rad` (`"rad"`), `Mrad` (`"mrad"`), `Deg` (`"deg"`) for schema-validated `EngineeringTable` columns and SI/display conversions.

2. **Vendor-Neutral Structural Results (`crates/cemp-structural`):**
   - Added `StructuralResultSet`, `StructuralResultBundle`, `StructuralResultSource`, `RawResultUnitMetadata`, `StructuralNodalDisplacement`, `StructuralSupportReaction`, `StructuralMemberInternalForce`, `StructuralResultSummary`, and `StructuralEngineeringTables`.
   - Enforces strict validation: finite floats (`NaN`/infinity rejected), explicit zeros preserved verbatim, duplicate row keys rejected, negative station `location_x` rejected, non-empty identifiers, and dimension-compatible `EngineeringUnit` checks.
   - Generates three validated `EngineeringTable`s (`structural.nodal_displacements`, `structural.support_reactions`, `structural.member_internal_forces`) and deterministic canonical SHA-256 digests (`canonical_sha256()`).

3. **Python RFEM Worker (`workers/rfem-python`):**
   - Added `rfem.results.preview` (`ReadOnly`, 0 Core requests) and `rfem.results.extract` (`DeliverableExport`, `requires_approval: True`, `non_idempotent_analysis`, `reconciliation_required_before_retry`).
   - `_preview_results_connected`: resolves target model by name + GUID, calls `has_results(model_id)` and `get_object_id_list(model_id)` (Service calls only), never calls `get_results` or solver RPCs.
   - `_extract_results_connected`: verifies `has_results == True`, calls batched `app.get_results(...)` for:
     - `STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS`
     - `STATIC_ANALYSIS_NODES_SUPPORT_FORCES` with explicit `dlubal.api.rfem.results.settings.COORDINATE_SYSTEM_GLOBAL` (`2`)
     - `STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES` with explicit `dlubal.api.rfem.results.settings.MEMBER_AXES_SYSTEM_MEMBER_AXES_X_Y_Z` (`2`)
   - `normalize_rfem_result_tables(...)`: normalizes tabular units (`mm`, `mrad`, `deg`, `kN`, `kN·m`/`kNm`, SI) into SI base units (`m`, `rad`, `N`, `N·m`), preserves member station order verbatim, keeps optional `m_t = None` when absent (`pd.NA`/`None`), preserves only actual RFEM support reaction rows (no fabricated zero-reaction rows), and enforces `close_connection()` via `try ... finally:`.

4. **Rust MCP Contracts, Security, Persistence & Harness (`apps/cemp-mcp`):**
   - Added `RfemResultsApprovalToken` bound to HMAC-SHA256 with the `results-` nonce domain and single-use `ApprovalLedger` replay protection, cross-domain isolation against `apply-` and `analyze-`, and canonical `results_plan_hash`.
   - Implemented `persist_and_verify_result_bundle(...)` and `verify_persisted_result_bundle_on_disk(...)` providing workspace-contained path validation, temp-file atomic write + rename, optional `manifest.json` `MetadataJson` registration, byte-for-byte SHA-256 disk readback comparison, and `VerificationLevel` 6 (`WorkflowVerified`) status reporting.
   - Registered MCP tools `cemp_rfem_results_preview` and `cemp_rfem_results_extract`.
   - Added staged CLI harness modes `--preview-results` and `--extract-results-live` (interactive TTY + `EXTRACT <MODEL> <GUID_PREFIX> <HASH_PREFIX>` confirmation gate).

---

## 2. Explicit Scope & Verification Boundaries

- **Solved Model Reuse:** Normal M6.5 extraction never runs `calculate_all()` or `calculate_specific()`.
- **No Unattended Live Extraction:** No live Core result extraction (`get_results`) has been executed autonomously against RFEM 6.16.
- **Verification Level Boundary:** M6.5 establishes `ContractVerified` (Level 5) and `WorkflowVerified` (Level 6). Independent engineering equilibrium review (`Level 7 / EngineeringChecked`) remains scoped to **M6.6**.

---

## 3. Operator Live Execution Protocol

Prerequisite: RFEM 6.16 is running locally (`127.0.0.1:9000`) with `CEMP_SCRATCH_M63_20261112.rf6` open and solved (`has_results() == True`), `CEMP_RFEM_API_KEY` (or live key env) and `CEMP_RFEM_APPROVAL_KEY` configured, and **no other gRPC client attached**.

### Step 1: Read-Only Results Preview (`0` Core Quota)

```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --preview-results --target-model-name CEMP_SCRATCH_M63_20261112 --expected-model-id 4f97ca73-98b6-409e-a469-ae86570b3868
```

Expected:
- Preflight passes.
- Read-only `rfem.results.preview` reports `has_results: true`, `core_requests_consumed: 0`.
- Outputs `results_plan_hash`, `output_path`, `confirmation_phrase`, and exact `--extract-results-live` command.

### Step 2: Live Gated Extraction & SHA-256 Disk Readback (`3` Core Calls)

Replace `<RESULTS_PLAN_HASH>` with the `results_plan_hash` printed by Step 1:

```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --extract-results-live --target-model-name CEMP_SCRATCH_M63_20261112 --expected-model-id 4f97ca73-98b6-409e-a469-ae86570b3868 --expected-plan-hash <RESULTS_PLAN_HASH>
```

Type the exact `EXTRACT CEMP_SCRATCH_M63_20261112 4f97ca73 <HASH_PREFIX>` confirmation phrase in the interactive terminal when prompted.

Expected:
- Extracts displacements, global support reactions, and member internal forces (`core_requests_consumed: 3`, `is_fake_solver: false`).
- Writes validated `StructuralResultBundle` JSON under workspace and verifies byte-for-byte SHA-256 readback (`readback_verified: true`, `verification_level: "WorkflowVerified"`).
- Exit code `0`.

Following successful operator live execution and artifact inspection, record the observed results in a future `rfem-live-results-acceptance-m6.5.md` acceptance record and update `ROADMAP.md` to `Accepted`.

