# CEMP Schedule Extraction Contract (`M7.4`)

**Crate:** `crates/cemp-schedule`  
**Schema Version:** `cemp.schedule.extraction_batch.v1`  
**Status:** Accepted (`M7.4`)

---

## 1. Purpose and Authority Boundary

`cemp.schedule.extraction_batch.v1` defines the vendor-neutral structured ingestion contract for external document extraction clients (such as LLMs reading construction scheduling exam PDFs, tender tables, or project baselines).

The contract enforces CEMP's strict separation of authority:

1. **External Extractor / LLM Role:** Reads documents, emits structured field proposals (`ExtractedField<T>`), declares explicit epistemic status (`ExtractionStatus`), preserves competing alternatives (`ExtractionAlternative<T>`), and attaches cryptographic source provenance (`EvidenceReference`).
2. **CEMP Deterministic Core Role:** Validates extraction syntax, depth bounds, cryptographic hashes, 1-based page/table provenance, referential consistency, units, and currencies (`validate_extraction_batch`); deterministically materializes valid drafts (`materialize_extraction_draft`); computes schedule dates/floats (M7.2) and costs/cash flows (M7.3) cleanly without trusting PDF answers.
3. **Human Operator Role:** Reviews flagged uncertainties, adjudicates conflicts, overrides/supplies missing fields with mandatory rationales (`HumanReviewRecord`), and signs approval bound to exact model and source-document SHA-256 hashes before export is allowed.

LLM extraction payloads cannot self-approve: `ExtractionBatch` applies `#[serde(deny_unknown_fields)]` and omits any approval or authority tokens, causing payloads containing forged fields such as `"approved": true` to fail deserialization immediately.

---

## 2. Typed Extraction Model

Key domain abstractions live across:

- [ids.rs](../../crates/cemp-schedule/src/ids.rs): `SourceDocumentId`, `ExtractionId`, `ExtractionItemId`, `HumanReviewId`, `ReviewerId`
- [extraction.rs](../../crates/cemp-schedule/src/extraction.rs): `ExtractionBatch`, `ExtractedField<T>`, `ExtractionAlternative<T>`, `ExtractionStatus`, `ProposedDuration`, `ProposedMoney`, `ExternalCpmReferenceNote`, and draft entity records (`ExtractedProjectDraft`, `ExtractedWbsDraft`, `ExtractedCalendarDraft`, `ExtractedCostAccountDraft`, `ExtractedResourceDraft`, `ExtractedActivityDraft`, `ExtractedDependencyDraft`, `ExtractedResourceAssignmentDraft`, `ExtractedConstraintDraft`)

### 2.1 Epistemic Status (`ExtractionStatus`)

Every extracted field carries one of eight explicit statuses:

| Status | Blocking Until Human Resolution | Meaning |
| --- | --- | --- |
| `explicit` | No (requires >= 1 `EvidenceReference`) | Verbatim value directly observed in clear document evidence |
| `user_provided` | No | Value explicitly supplied by the user outside extracted PDF bytes |
| `resolved_by_human` | No | Prior uncertainty resolved and documented via `HumanReviewRecord` |
| `inferred` | **Yes** | Interpreted by extractor; requires human verification |
| `ambiguous` | **Yes** | Document supports multiple plausible values |
| `illegible` | **Yes** | Text/cell/scan unreadable; value never fabricated |
| `missing` | **Yes** | Absent from source document; value never invented |
| `conflicting` | **Yes** | Multiple citations disagree; preserves alternatives and evidence |

### 2.2 Precision, Units, Currency & Reference CPM Isolation

- **Durations (`ProposedDuration`):** Stored as `ExactDecimal` paired with `DurationUnit` (`Seconds`, `Minutes`, `Hours`, `CalendarDays24h`, `ExplicitWorkdays { minutes_per_workday }`). Conversion via `to_schedule_duration()` / `to_signed_duration()` requires an exact whole number of canonical seconds (`1 tick = 1 second`) and rejects non-integer seconds instead of silently rounding or truncating.
- **Monetary Amounts (`ProposedMoney`):** Uses `ExactDecimal` and `Option<CurrencyCode>`. Any extracted monetary value missing an explicit currency code emits `MISSING_CURRENCY` and blocks unattended materialization rather than defaulting to `USD`.
- **Auxiliary Confidence (`confidence_bps`):** Optional integer basis points (`0..=10000`) validated purely as metadata — never `f32`/`f64` and never treated as engineering authority.
- **External CPM Notes (`ExternalCpmReferenceNote`):** Pre-calculated dates, floats, or critical-path claims extracted from answer keys remain strictly advisory strings inside `SourceProvenance::external_reference_notes`. Draft materialization leaves `ScheduleModel.calculation_results = None`.

---

## 3. Extraction Validation & Materialization

- **`validate_extraction_batch`** ([extraction_validation.rs](../../crates/cemp-schedule/src/extraction_validation.rs)): Enforces JSON nesting depth, collection bounds (`ExtractionLimits`), text sanitization, 1-based provenance rules, unique `ExtractionItemId`s, duplicate code checks, WBS cycles, self-dependencies, unit compatibility (`traceable_unit_conversion_factor`), and currency completeness.
- **`materialize_extraction_draft`** ([import_draft.rs](../../crates/cemp-schedule/src/import_draft.rs)): Deterministically constructs canonical M7.1 entities when extraction validation passes, preserving `MaterializedIdMap`, attaching `SourceProvenance::field_provenance`, populating `revision.source_artifacts`, running `ScheduleModel::validate_strict()`, and keeping M7.2/M7.3 calculation fields clean (`None`).

---

## 4. Compatibility Note (M7.3 Resource Unit Unification)

During M7.4 pre-audit, strict model validation (`validation::validate_resource_assignments`) previously required exact `ResourceUnit` equality (`!=`), while M7.3 costing (`resource_cost::traceable_unit_conversion_factor`) already supported deterministic metric conversion (`Kilograms <-> Tonnes`). Both strict validation and extraction validation now share `traceable_unit_conversion_factor` so metric `kg`/`tonne` schedules validate and calculate end-to-end while genuinely incompatible units continue to fail with `RESOURCE_UNIT_MISMATCH`.
