# CEMP Schedule Provenance & Human Review Gate (`M7.4`)

**Crate:** `crates/cemp-schedule`  
**Review Schema Version:** `cemp.schedule.human_review.v1`  
**Policy Version:** `cemp.review_policy.v1`  
**Status:** Accepted (`M7.4`)

---

## 1. Cryptographic Document & Field Provenance

Defined in [extraction_provenance.rs](../../crates/cemp-schedule/src/extraction_provenance.rs) and integrated into [schema.rs](../../crates/cemp-schedule/src/schema.rs):

- **Content-Addressed Identity:** Source documents are identified by `SourceDocumentId` and lowercase 64-char SHA-256 (`document_sha256`), never by file name or directory path.
- **Byte Verification Boundary:** `verify_source_document_bytes(&doc, bytes)` hashes supplied in-memory bytes using `Sha256` without performing host filesystem reads inside domain types. Declared metadata hashes set `bytes_independently_verified = false` until verified against actual bytes.
- **Path & Text Security:** `document_name` rejects empty/untrimmed values, `/`, `\`, `..`, and control characters; `ExtractionLimits` bounds nesting depth (`max_json_depth`), text lengths, page/row numbers, evidence counts, and entity collections.
- **1-Based Citations (`EvidenceReference`):** `pdf_page >= 1` (and `<= page_count` when present), `row_index >= 1`, required `table_id` + `row_index` for `TableCell`/`TableRow`, optional `BoundingRegion` stored strictly in `ExactDecimal` (no floats), and SHA-256 equality check against `SourceDocumentDescriptor`.
- **Canonical Provenance Continuity:** M7.1 `SourceProvenance` carries backward-compatible optional fields `source_document_id`, `source_document_sha256`, `field_provenance`, and `external_reference_notes`, linking canonical activities to exact document citations and revision `source_artifacts`.

---

## 2. Human Review & Audit Preservation

Defined in [human_review.rs](../../crates/cemp-schedule/src/human_review.rs):

- **`HumanReviewRecord`** binds a verified `ReviewerIdentity` (`reviewer_id`, `display_name`, optional `role`), `ReviewDecision` (`Approved`, `Rejected`, `RequiresCorrection`, `ResolvedWithModification`), `review_policy_version`, and exact cryptographic hashes:
  - `bound_source_document_hashes` (`SourceDocumentId -> SHA-256`)
  - `bound_extraction_batch_sha256`
  - `bound_reviewed_model_sha256`
  - `bound_project_id` and `bound_schedule_revision`
- **`apply_human_review_to_batch`** clones the untrusted extraction batch (never mutating the input in place) and executes `FieldReviewAction` decisions (`ConfirmProposed`, `SelectAlternative`, `OverrideValue`, `ConfirmNotApplicable`, `RejectField`):
  - Overwritten proposals and competing alternatives remain preserved inside `field.alternatives` together with original evidence references.
  - Rationale is mandatory whenever overall review decision requires it (`Rejected`, `RequiresCorrection`, `ResolvedWithModification`) or when overriding values, rejecting fields, marking fields N/A, or adjudicating `Conflicting` evidence.
  - Emits full `ReviewAuditChange` entries per resolved field.

---

## 3. Export Eligibility Gate

Implemented in `check_schedule_export_eligibility` ([import_draft.rs](../../crates/cemp-schedule/src/import_draft.rs)):

| Status | Condition |
| --- | --- |
| `blocked_unresolved_extraction` | Supplied `ExtractionBatch` fails validation or contains unresolved uncertainty / missing currency |
| `blocked_provenance_mismatch` | Source document SHA-256 mismatches across batch descriptors, model activity provenance, `source_artifacts`, or review record |
| `blocked_invalid_schedule_model` | Materialized `ScheduleModel` fails `validate_strict()` (e.g., cycles, dangling references, unit mismatch) |
| `blocked_missing_review` | No `HumanReviewRecord`, non-approving decision (`Rejected` / `RequiresCorrection`), or `RejectField` present |
| `blocked_stale_approval` | Review hash, `bound_project_id`, `bound_schedule_revision`, or `revision.model_sha256` differs from current canonical model SHA-256 after any edit |
| `eligible_for_export` | Resolved extraction + matching provenance + valid `ScheduleModel` + bound approving human review |

### Boundary Distinction

Passing M7.4 extraction validation, human schedule review, or export eligibility advances schedule authority (`ScheduleAuthorityStatus::HumanReviewed`) only within the scheduling domain and **never** alters structural engineering checks or grants structural `VerificationLevel::EngineeringChecked`.
