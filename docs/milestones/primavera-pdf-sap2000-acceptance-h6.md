# Milestone H6 — Primavera P6 Completeness, PDF-to-Schedule Worker & SAP2000 Offline Contract Adapter Acceptance Record

- **Milestone:** `H6` (Post-M8 Hardening Phase 6, per `CEMP_HARDENING_ROADMAP.md`)
- **Date:** 2026-11-18
- **Repository:** `berkaycari/civil-engineering-mcp-platform` (`main`)
- **Starting Baseline (`H3` Accepted):** `4537e39265c0f1eaf7c8db29140585af26234ef9`
- **Sequencing Note:** Executed **H6 before H4 and H5** per explicit owner authorization; `H4`, `H5`, `H7`, and `H8` were not started.
- **Subphase Commits:**
  - `4ec2ba5` — `fix(primavera): complete artifact registration and schedule fidelity` (`H6.1`)
  - `7a3825e` — `refactor(mcp): normalize scheduling tool namespace` (`H6.2`)
  - `6a9ea78` — `feat(schedule): add evidence-backed PDF extraction worker` (`H6.3`)
  - `ba8d1b2` — `feat(sap2000): add typed offline worker contract` (`H6.4`)
- **Status:** **Implemented & Verified Offline (`H6.1`–`H6.5`)** — Live CSI SAP2000 remains `BLOCKED (SAP2000 not installed)` and live Oracle Primavera P6 25.12 GUI database round-trip remains `UNVERIFIED` pending interactive operator execution of the protocol in Section 3.

---

## 1. Implemented Deliverables

| Subphase / Audit ID | Implemented Behavior | Primary Files / Components |
| :--- | :--- | :--- |
| **`H6.1` (`P6-001`, `P6-002`)** | Added Turkish `Windows1254` (`CP1254`) and `AutoWithLegacyFallback` XER decoding with explicit `XER_HEURISTIC_ENCODING_FALLBACK` warnings; added Cost Accounts (`ACCOUNT`, `TASK.acct_id`, `TASKRSRC.acct_id`), Activity Codes (`ACTVTYPE`, `ACTVCODE`, `TASKACTV`), User Defined Fields (`UDFTYPE`, `UDFVALUE`), and Linked Baselines (`PROJECT.sum_base_proj_id`/`orig_proj_id`, `<BaselineProject>`); wired automatic `ArtifactManifest` registration (`ScheduleXer` / `SchedulePmxml`) with project/revision checks and atomic rollback on failure | `crates/cemp-primavera/src/{encoding.rs, p6_extensions.rs, export_canonical.rs, xer_mapping.rs, xer_audit.rs, xer_export.rs, pmxml_export.rs, export_profile.rs}`, `apps/cemp-mcp/src/workflows/scheduling/primavera.rs` |
| **`H6.2` (`MCP-001`)** | Normalized the 6 scheduling MCP tools to `cemp_schedule_*` (`cemp_schedule_build`, `cemp_schedule_validate`, `cemp_schedule_primavera_export`, `cemp_schedule_xer_audit`, `cemp_schedule_what_if`, `cemp_schedule_compare`) and verified zero legacy or duplicate names in `ListTools` | `apps/cemp-mcp/src/lib.rs`, `apps/cemp-mcp/src/workflows/scheduling/*.rs`, `apps/cemp-mcp/tests/{stdio_handshake_test.rs, primavera_mcp_e2e_stdio_test.rs, scheduling_mcp_tests.rs}` |
| **`H6.3` (PDF-to-Schedule Worker)** | Added optional `[pdf]` extra (`pypdf`, `pdfplumber`) to `workers/python-runtime/pyproject.toml` while keeping base `dependencies = []`; implemented `cemp.pdf.extract_schedule_candidates.v1` emitting `cemp.schedule.extraction_batch.v1` with 1-based page/row/table/bounding-box `EvidenceReference` and failing closed on encrypted (`ERR_ENCRYPTED_PDF`), corrupted (`ERR_CORRUPTED_PDF`), empty (`ERR_EMPTY_PDF`), and scanned/image-only (`ERR_SCANNED_IMAGE_ONLY_PDF`) PDFs; exposed `cemp_schedule_pdf_extract` enforcing M7.4 `HumanReviewRecord` before Primavera export | `workers/python-runtime/cemp_python_worker/pdf_schedule.py`, `workers/python-runtime/cemp_python_worker/{registry.py, probe.py, host.py}`, `crates/cemp-python-runtime/src/registry.rs`, `apps/cemp-mcp/src/workflows/scheduling/pdf_extract.rs`, `apps/cemp-mcp/tests/scheduling_mcp_tests.rs` |
| **`H6.4` (`SAP-001`)** | Added typed SAP2000 extensions (`Sap2000ModelMetadata`, `Sap2000UnitPreset`); created `workers/sap2000-dotnet/Cemp.Sap2000.sln` (`.NET 10`, `cemp.worker.ipc` v1.1 + `cemp.artifact_transport.v1`, `JsonUnmappedMemberHandling.Disallow`) isolating Windows STA COM (`CSI.SAP2000.API.SapObject`) to report `BLOCKED (SAP2000 not installed)` in live mode and providing deterministic `--allow-mock-host` offline contract responses (`is_mock_data: true`, `ContractVerified`); exposed `cemp_sap2000_health`, `cemp_sap2000_model_inspect`, `cemp_sap2000_analysis_preview`, `cemp_sap2000_results_extract` (`54` total MCP tools) | `crates/cemp-structural/src/sap2000_extensions.rs`, `workers/sap2000-dotnet/**`, `apps/cemp-mcp/src/workers/sap2000.rs`, `apps/cemp-mcp/src/workflows/sap2000.rs`, `apps/cemp-mcp/tests/sap2000_contract_test.rs`, `.github/workflows/rust-ci.yml` |

---

## 2. Capability & Truthfulness Matrix

### Primavera P6 (`cemp-primavera`)

| Feature | XER Import/Audit | XER Export | PMXML Export | Certification / Status |
| :--- | :--- | :--- | :--- | :--- |
| Activities, WBS, Dependencies, Calendars, Resources, Cost Accounts | Supported | Supported | Supported | Offline round-trip verified (`cemp-primavera` tests) |
| Activity Codes (`ACTVTYPE`, `ACTVCODE`, `TASKACTV`) | Supported | Supported | Supported | Offline round-trip verified |
| User Defined Fields (`UDFTYPE`, `UDFVALUE`) | Supported | Supported | Supported | Offline round-trip verified |
| Linked Baselines (`sum_base_proj_id`, `orig_proj_id`, `<BaselineProject>`) | Supported | Supported | Supported | Offline round-trip verified |
| Turkish `CP1254` / `CP1252` & Heuristic Fallback Warning | Supported | UTF-8 / explicit | UTF-8 | Unit tested with `XER_HEURISTIC_ENCODING_FALLBACK` |
| Live Oracle Primavera P6 25.12 GUI Import | — | Synthetic / Template-backed | Synthetic | **`UNVERIFIED`** live GUI import (requires operator P6 25.12 GUI check) |

### CSI SAP2000 (`cemp-sap2000-worker`)

| Capability | Offline Mock (`--allow-mock-host`) | Live Host Mode | Verification Level |
| :--- | :--- | :--- | :--- |
| `cemp.sap2000.health.v1` | `status: "mock_offline_contract"`, `is_mock_data: true` | `status: "BLOCKED"`, `SAP2000 not installed` | `ContractVerified` |
| `cemp.sap2000.model.inspect.v1` | Deterministic mock summary (`is_mock_data: true`) | Fails closed (`SAP2000_NOT_INSTALLED`) | `ContractVerified` |
| `cemp.sap2000.analysis.run.v1` | Deterministic mock preview (`is_mock_data: true`) | Fails closed (`SAP2000_NOT_INSTALLED`) | `ContractVerified` |
| `cemp.sap2000.results.extract.v1` | Deterministic SI mock tables (`is_mock_data: true`) | Fails closed (`SAP2000_NOT_INSTALLED`) | `ContractVerified` |

---

## 3. Operator Primavera P6 25.12 GUI Verification Protocol (`UNVERIFIED` Boundary)

1. Export a clean reference `.xer` template directly from Primavera P6 25.12 (containing `CURRTYPE`, `UMEASURE`, and global dictionaries).
2. Run `cemp_schedule_pdf_extract` on a digital schedule PDF, review & sign `HumanReviewRecord` (`Approved`), and export via `cemp_schedule_primavera_export` using the genuine P6 25.12 template (ensuring a root `PROJWBS` row with `proj_node_flag = 'Y'` is present).
3. Import the generated `.xer` into Primavera P6 25.12 (`File -> Import -> Primavera P6 (XER)`), verify Project Name, WBS, Activities, Predecessors, Cost Accounts, Activity Codes, UDFs, and Turkish characters (`Ş`, `Ğ`, `İ`, `ı`, `ş`, `ğ`), then re-export and audit with `cemp_schedule_xer_audit`.

---

## 4. Known Limitations & Out-of-Scope Boundaries

- **Live SAP2000:** CSI SAP2000 is not installed on this workstation; live COM execution is **BLOCKED** and tested only up to fail-closed COM ProgID discovery.
- **Live Primavera P6 25.12 GUI:** Interactive P6 25.12 database import/export remains **`UNVERIFIED`** until executed by an operator.
- **GitHub Actions CI:** Automatic `push`/`pull_request` triggers in `.github/workflows/rust-ci.yml` were disabled (`workflow_dispatch` only) per owner request due to monthly GitHub CI quota exhaustion; cross-platform Ubuntu/macOS CI runs are therefore **`UNVERIFIED`** for H6, while full Windows local gates (`fmt`, `check`, `test`, `test --release`, `clippy`, Python `ruff`/`unittest`, `.NET 10` AutoCAD + SAP2000) passed locally.
- **Scanned PDFs / OCR:** `cemp.pdf.extract_schedule_candidates.v1` intentionally refuses scanned/image-only PDFs (`ERR_SCANNED_IMAGE_ONLY_PDF`) rather than running nondeterministic OCR.
- **Deferred Phases:** `H4` (Excel), `H5` (RFEM), `H7` (MCP catalog profiles), and `H8` (DASK E2E) remain unstarted.
