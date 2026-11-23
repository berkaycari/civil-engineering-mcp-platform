# M7.4 Acceptance Record — PDF-to-Schedule Extraction Contract, Provenance & Human Review

**Date:** 2026-11-14  
**Milestone:** M7.4 — PDF-to-Schedule Extraction Contract, Provenance & Human Review (`crates/cemp-schedule`)  
**Status:** **ACCEPTED**  
**Branch:** `main`  
**Previous Accepted Commit:** `9cdeb5aeb858a21b77ec750bb3c1c27e833905f` (`M7.3 — Budget, Resource Cost & Cash Flow Engine`)

---

## 1. Scope & Architectural Authority Contract

M7.4 establishes the typed extraction ingestion contract, cryptographic source document & field-level provenance model, epistemic uncertainty handling, non-destructive human review workflow, controlled canonical model materialization, and mandatory human-approval export eligibility gate strictly inside `crates/cemp-schedule`.

Core authority rule preserved throughout:

- **External Extractor / LLM:** Submits structured proposals (`ExtractionBatch`, `cemp.schedule.extraction_batch.v1`) carrying explicit `ExtractionStatus` markers and source citations (`EvidenceReference`); cannot self-approve (`#[serde(deny_unknown_fields)]`, no approval fields).
- **CEMP Core (`cemp-schedule`):** Enforces security/depth/text limits (`ExtractionLimits`), verifies document SHA-256 digests (`verify_source_document_bytes`), validates extraction consistency (`validate_extraction_batch`), deterministically materializes clean `ScheduleModel` instances with `calculation_results = None`, and computes CPM/cost results via M7.2/M7.3 without trusting PDF answer-key figures.
- **Human Operator:** Reviews flagged uncertainties, supplies/selects/overrides values with mandatory rationales (`HumanReviewRecord`, `cemp.schedule.human_review.v1`), and cryptographically binds approval to the reviewed model SHA-256, source document SHA-256 hashes, project ID, and schedule revision.

`cemp-schedule` retains zero dependency on `cemp-structural`, `cemp-dask`, PDF OCR engines, external LLM clients, Primavera `XER`/`PMXML` I/O (`M7.5`–`M7.6`), MCP handlers (`M7.7`), or M8 Python worker runtimes.

### Implemented Capabilities

1. **Strongly Typed M7.4 Identifiers (`src/ids.rs`):**
   - Added `SourceDocumentId`, `ExtractionId`, `ExtractionItemId`, `HumanReviewId`, and `ReviewerId` via `define_schedule_id!`.
2. **Cryptographic Document & Evidence Provenance (`src/extraction_provenance.rs`, `src/schema.rs`):**
   - `SourceDocumentDescriptor` keyed by `SourceDocumentId` and lowercase 64-char `document_sha256` (never path strings); rejects directory traversal (`/`, `\`, `..`) and control characters in `document_name`.
   - `verify_source_document_bytes` hashes in-memory bytes cleanly and distinguishes declared vs independently verified byte digests (`bytes_independently_verified`).
   - `EvidenceReference` enforces strict 1-based `pdf_page >= 1` (`<= page_count` when declared) and 1-based `row_index >= 1`, required `table_id` + `row_index` for `TableCell`/`TableRow`, and `ExactDecimal` `BoundingRegion` (no floats).
   - Extended M7.1 `SourceProvenance` backward-compatibly with optional `source_document_id`, `source_document_sha256`, `field_provenance`, and `external_reference_notes`.
3. **Structured Extraction Contract (`src/extraction.rs`):**
   - Added `ExtractionBatch` (`cemp.schedule.extraction_batch.v1`), `ExtractedField<T>`, `ExtractionAlternative<T>`, `ExtractionStatus` (`Explicit`, `Inferred`, `Ambiguous`, `Illegible`, `Missing`, `Conflicting`, `UserProvided`, `ResolvedByHuman`), `ProposedDuration` (strict exact integer-second conversion, rejecting fractional-second silent truncation), `ProposedMoney`, and `ExternalCpmReferenceNote`.
   - Added pre-DOM nesting depth guard (`enforce_json_nesting_depth`), strict `ExtractionBatch::from_json_str`, and timestamp-invariant `canonical_sha256` (ignoring `extracted_at`).
4. **Deterministic Extraction Validation (`src/extraction_validation.rs`):**
   - `validate_extraction_batch` detects blocking vs warning/info diagnostics for depth/collection bounds, provenance errors, duplicate `ExtractionItemId`/codes, WBS cycles, self-dependencies, unresolved `ExtractionStatus` variants, missing currencies (`MISSING_CURRENCY`), invalid durations, unit mismatches, and invalid `confidence_bps` (> 10,000 bps).
5. **Non-Destructive Human Review (`src/human_review.rs`):**
   - `HumanReviewRecord` (`cemp.schedule.human_review.v1`), `ReviewerIdentity`, `ReviewDecision` (`Approved`, `Rejected`, `RequiresCorrection`, `ResolvedWithModification`), `FieldReviewAction` (`ConfirmProposed`, `SelectAlternative`, `OverrideValue`, `ConfirmNotApplicable`, `RejectField`), `validate_human_review_record`, and `apply_human_review_to_batch`.
   - Preserves original extracted proposals, competing alternatives, and citations inside `alternatives` + `ReviewAuditChange`; enforces non-empty rationales on modifications, conflict adjudications, N/A decisions, and rejections.
6. **Draft Materialization & Export Gate (`src/import_draft.rs`):**
   - `materialize_extraction_draft` deterministically builds canonical M7.1 entities when valid/resolved, preserves `MaterializedIdMap`, sets `calculation_results = None`, attaches `field_provenance` and `external_reference_notes`, populates `revision.source_artifacts`, and runs `ScheduleModel::validate_strict()`.
   - `check_schedule_export_eligibility` enforces all 6 terminal gate states (`BlockedMissingReview`, `BlockedUnresolvedExtraction`, `BlockedInvalidScheduleModel`, `BlockedStaleApproval`, `BlockedProvenanceMismatch`, `EligibleForExport`) without touching `cemp-structural` `VerificationLevel::EngineeringChecked`.
7. **Scoped M7.3 Resource Unit Compatibility Repair (`src/validation.rs`):**
   - Replaced raw `&asn.unit_of_measure != res_unit` equality check in `validation::validate_resource_assignments` with `resource_cost::traceable_unit_conversion_factor(&asn.unit_of_measure, res_unit).is_none()`, enabling traceable `Kilograms <-> Tonnes` schedules to pass `ScheduleModel::validate_strict()` and `CostEngine` end-to-end while keeping incompatible units blocked (`RESOURCE_UNIT_MISMATCH`).

---

## 2. Modified & Created Files

- `crates/cemp-schedule/src/ids.rs`
- `crates/cemp-schedule/src/schema.rs`
- `crates/cemp-schedule/src/validation.rs`
- `crates/cemp-schedule/src/lib.rs`
- `crates/cemp-schedule/src/extraction_provenance.rs` *(new)*
- `crates/cemp-schedule/src/extraction.rs` *(new)*
- `crates/cemp-schedule/src/extraction_validation.rs` *(new)*
- `crates/cemp-schedule/src/human_review.rs` *(new)*
- `crates/cemp-schedule/src/import_draft.rs` *(new)*
- `crates/cemp-schedule/tests/schedule_model_validation_tests.rs`
- `crates/cemp-schedule/tests/extraction_provenance_tests.rs` *(new)*
- `crates/cemp-schedule/tests/human_review_and_gate_tests.rs` *(new)*
- `docs/architecture/cemp-schedule-extraction-contract.md` *(new)*
- `docs/architecture/cemp-schedule-provenance-and-human-review.md` *(new)*
- `docs/milestones/primavera-p6-milestone-plan-m7.md`
- `docs/milestones/extraction-review-acceptance-m7.4.md` *(this record)*
- `ROADMAP.md`

---

## 3. Local Verification Evidence

All verification ran strictly offline on Windows (`main`); no remote push or remote CI trigger was executed:

- `cargo fmt --all -- --check` — **PASSED**
- `cargo check --workspace --all-targets` — **PASSED**
- `cargo clippy --workspace --all-targets -- -D warnings` — **PASSED** (`0` warnings)
- `cargo test -p cemp-schedule` — **PASSED** (`45` integration tests + `1` compile-fail doctest across `10` test executables; `0` failed, `0` ignored):
  - `extraction_provenance_tests`: `4` passed
  - `human_review_and_gate_tests`: `4` passed (including `Kilograms <-> Tonnes` strict validation + M7.2/M7.3 calculation integration and all 6 export gate states / staleness checks)
  - Existing M7.1–M7.3 suites (`calendar_engine_tests` `5`, `cash_flow_and_scurve_tests` `3`, `cost_and_fx_tests` `4`, `cost_performance_tests` `1`, `cpm_engine_tests` `6`, `cpm_performance_tests` `1`, `domain_entities_tests` `7`, `schedule_model_validation_tests` `10`, `ids.rs` doctest `1`) — all **PASSED**
- `cargo test --workspace --all-targets` — **PASSED** (`393` passed, `0` failed, `0` ignored across `54` suites)
- `cargo test --workspace --release` — **PASSED** (`395` passed including doc-tests, `0` failed, `0` ignored across `64` suites)
- `git diff --check` — **PASSED**
- `graphify update .` — **PASSED** (`graphify-out` updated incrementally; not committed)

---

## 4. Known Scope Boundaries & Deferred Work

- **Not in M7.4 (Deferred):** Native PDF OCR / vision / PDF byte parser inside Rust core, external LLM API orchestration, Primavera P6 `.xer` reader & schedule audit (`M7.5`), Primavera `PMXML` / `.xer` writer (`M7.6`), MCP scheduling tools (`M7.7`), and live Primavera P6 interoperability verification (`M7.8`).
