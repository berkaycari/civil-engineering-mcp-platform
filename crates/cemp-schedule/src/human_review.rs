//! Human review records, field-level adjudication, audit preservation, and
//! cryptographic approval bindings (`cemp.schedule.human_review.v1`).
//!
//! Authority rule: an AI extractor proposes and flags uncertainty; only an explicit
//! human review record bound to the exact reviewed model revision and source document
//! SHA-256 digests can authorize downstream commitment or export.

use crate::extraction::{
    enforce_json_nesting_depth, ExtractedField, ExtractionAlternative, ExtractionBatch,
    ExtractionError, ExtractionStatus,
};
use crate::extraction_provenance::{
    validate_sha256_hex, validate_untrusted_text, ExtractionLimits, ExtractionProvenanceError,
};
use crate::ids::{ExtractionItemId, HumanReviewId, ProjectId, ReviewerId, SourceDocumentId};
use crate::time::TimestampUtc;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Current canonical schema version for [`HumanReviewRecord`].
pub const HUMAN_REVIEW_SCHEMA_VERSION: &str = "cemp.schedule.human_review.v1";

/// Current canonical human review policy version.
pub const CURRENT_REVIEW_POLICY_VERSION: &str = "cemp.review_policy.v1";

/// Errors arising when validating or applying a [`HumanReviewRecord`].
#[derive(Error, Debug)]
pub enum HumanReviewError {
    #[error("Malformed human review JSON payload: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Human review JSON depth {depth} exceeds configured limit {max_depth}")]
    JsonDepthExceeded { depth: usize, max_depth: usize },
    #[error("Missing required top-level field 'schema_version'")]
    MissingSchemaVersion,
    #[error("Unsupported human review schema_version '{found}'; expected '{expected}'")]
    UnsupportedSchemaVersion { found: String, expected: String },
    #[error("Invalid reviewer metadata: {0}")]
    InvalidReviewer(String),
    #[error("Invalid policy or binding field: {0}")]
    InvalidBinding(String),
    #[error("Missing required rationale: {0}")]
    MissingDecisionRationale(String),
    #[error("Field decision count {count} exceeds configured limit {max}")]
    LimitExceeded { count: usize, max: usize },
    #[error("Duplicate field review decision for ({extraction_item_id}, '{field_path}')")]
    DuplicateFieldDecision {
        extraction_item_id: ExtractionItemId,
        field_path: String,
    },
    #[error("Field decision target not found: ({extraction_item_id}, '{field_path}')")]
    UnknownFieldTarget {
        extraction_item_id: ExtractionItemId,
        field_path: String,
    },
    #[error("Invalid alternative index {index} (available: {available}) for ({extraction_item_id}, '{field_path}')")]
    InvalidAlternativeIndex {
        extraction_item_id: ExtractionItemId,
        field_path: String,
        index: usize,
        available: usize,
    },
    #[error("Invalid field decision for ({extraction_item_id}, '{field_path}'): {reason}")]
    InvalidFieldDecision {
        extraction_item_id: ExtractionItemId,
        field_path: String,
        reason: String,
    },
    #[error("Replacement value could not be decoded for ({extraction_item_id}, '{field_path}'): {reason}")]
    ReplacementTypeMismatch {
        extraction_item_id: ExtractionItemId,
        field_path: String,
        reason: String,
    },
    #[error("Batch binding mismatch: {0}")]
    BatchMismatch(String),
    #[error("Extraction error: {0}")]
    Extraction(#[from] ExtractionError),
    #[error("Provenance error: {0}")]
    Provenance(#[from] ExtractionProvenanceError),
}

/// Identified human reviewer authorizing or adjudicating extracted schedule data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewerIdentity {
    pub reviewer_id: ReviewerId,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

/// Overall review outcome recorded by the human operator.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDecision {
    /// Reviewed model approved as-is with no blocking unresolved items.
    Approved,
    /// Reviewed extraction/model explicitly rejected and blocked from export.
    Rejected,
    /// Returned for correction; export remains blocked.
    RequiresCorrection,
    /// Reviewer resolved uncertainties/modifications and approved the resulting revision.
    ResolvedWithModification,
}

impl ReviewDecision {
    /// Returns `true` only when this decision grants human approval for the bound revision.
    pub const fn grants_approval(self) -> bool {
        matches!(self, Self::Approved | Self::ResolvedWithModification)
    }

    /// Returns `true` when an overall rationale text must be supplied.
    pub const fn requires_rationale(self) -> bool {
        matches!(
            self,
            Self::Rejected | Self::RequiresCorrection | Self::ResolvedWithModification
        )
    }
}

/// Specific resolution action taken by a reviewer on a single extracted field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FieldReviewAction {
    /// Confirms the existing proposed value on the extracted field.
    ConfirmProposed,
    /// Selects candidate `alternative_index` from `field.alternatives`.
    SelectAlternative { alternative_index: usize },
    /// Supplies or overrides the field value explicitly as a typed JSON payload.
    OverrideValue {
        replacement_value: serde_json::Value,
    },
    /// Confirms an optional missing/uncertain field is intentionally omitted (`None`).
    ConfirmNotApplicable,
    /// Marks the extracted field rejected and keeps export blocked.
    RejectField,
}

/// Auditable human decision bound to a single extracted field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldReviewDecision {
    pub extraction_item_id: ExtractionItemId,
    /// Canonical field name on the target extraction draft item (e.g., `"original_duration"`).
    pub field_path: String,
    pub action: FieldReviewAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    pub reviewed_at: TimestampUtc,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_note: Option<String>,
}

/// Immutable cryptographic human review and approval record.
///
/// Bound simultaneously to:
/// - exact source document SHA-256 hashes,
/// - exact canonical [`ExtractionBatch`] SHA-256,
/// - exact canonical [`crate::ScheduleModel`] SHA-256,
/// - target [`ProjectId`] and schedule `revision_number`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HumanReviewRecord {
    pub schema_version: String,
    pub review_id: HumanReviewId,
    pub reviewer: ReviewerIdentity,
    pub decision: ReviewDecision,
    pub reviewed_at: TimestampUtc,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_rationale: Option<String>,
    pub review_policy_version: String,
    pub bound_source_document_hashes: BTreeMap<SourceDocumentId, String>,
    pub bound_extraction_batch_sha256: String,
    pub bound_reviewed_model_sha256: String,
    pub bound_project_id: ProjectId,
    pub bound_schedule_revision: u64,
    #[serde(default)]
    pub field_decisions: Vec<FieldReviewDecision>,
}

impl HumanReviewRecord {
    /// Parses a [`HumanReviewRecord`] strictly while enforcing nesting and collection limits.
    pub fn from_json_str(raw: &str, limits: &ExtractionLimits) -> Result<Self, HumanReviewError> {
        enforce_json_nesting_depth(raw, limits.max_json_depth).map_err(|e| match e {
            ExtractionError::JsonDepthExceeded { depth, max_depth } => {
                HumanReviewError::JsonDepthExceeded { depth, max_depth }
            }
            other => HumanReviewError::Extraction(other),
        })?;
        let header: serde_json::Value = serde_json::from_str(raw)?;
        let Some(version) = header.get("schema_version").and_then(|v| v.as_str()) else {
            return Err(HumanReviewError::MissingSchemaVersion);
        };
        if version != HUMAN_REVIEW_SCHEMA_VERSION {
            return Err(HumanReviewError::UnsupportedSchemaVersion {
                found: version.to_string(),
                expected: HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
            });
        }
        let rec: Self = serde_json::from_value(header)?;
        if rec.field_decisions.len() > limits.max_field_decisions {
            return Err(HumanReviewError::LimitExceeded {
                count: rec.field_decisions.len(),
                max: limits.max_field_decisions,
            });
        }
        Ok(rec)
    }

    /// Computes a deterministic SHA-256 digest over the canonicalized review record.
    pub fn canonical_sha256(&self) -> Result<String, HumanReviewError> {
        let mut copy = self.clone();
        copy.field_decisions.sort_by(|a, b| {
            (&a.extraction_item_id, &a.field_path).cmp(&(&b.extraction_item_id, &b.field_path))
        });
        let bytes = serde_json::to_vec(&copy)?;
        Ok(hex::encode(Sha256::digest(&bytes)))
    }
}

/// Traceable audit record of a single applied human field resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewAuditChange {
    pub extraction_item_id: ExtractionItemId,
    pub field_path: String,
    pub previous_status: ExtractionStatus,
    pub resulting_status: ExtractionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_value_json: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resulting_value_json: Option<serde_json::Value>,
    pub reviewer_id: ReviewerId,
    pub reviewed_at: TimestampUtc,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
}

/// Non-destructive output of applying a [`HumanReviewRecord`] onto a cloned [`ExtractionBatch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewApplicationResult {
    pub resolved_batch: ExtractionBatch,
    pub applied_changes: Vec<ReviewAuditChange>,
    pub rejected_field_count: usize,
}

/// Validates review identity, rationale rules, policy metadata, and cryptographic bindings against `batch`.
pub fn validate_human_review_record(
    review: &HumanReviewRecord,
    batch: &ExtractionBatch,
    limits: &ExtractionLimits,
) -> Result<(), HumanReviewError> {
    if review.schema_version != HUMAN_REVIEW_SCHEMA_VERSION {
        return Err(HumanReviewError::UnsupportedSchemaVersion {
            found: review.schema_version.clone(),
            expected: HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
        });
    }
    review
        .review_id
        .validate()
        .map_err(|e| HumanReviewError::InvalidBinding(e.to_string()))?;
    review
        .reviewer
        .reviewer_id
        .validate()
        .map_err(|e| HumanReviewError::InvalidReviewer(e.to_string()))?;
    if review.reviewer.display_name.trim().is_empty() {
        return Err(HumanReviewError::InvalidReviewer(
            "reviewer.display_name must be non-empty".to_string(),
        ));
    }
    validate_untrusted_text(
        "reviewer.display_name",
        &review.reviewer.display_name,
        limits.max_label_chars,
        false,
    )?;
    if let Some(role) = &review.reviewer.role {
        validate_untrusted_text("reviewer.role", role, limits.max_label_chars, false)?;
    }

    if review.review_policy_version.trim().is_empty() {
        return Err(HumanReviewError::InvalidBinding(
            "review_policy_version must be non-empty".to_string(),
        ));
    }
    validate_untrusted_text(
        "review_policy_version",
        &review.review_policy_version,
        limits.max_label_chars,
        false,
    )?;

    if review.decision.requires_rationale()
        && review
            .decision_rationale
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
    {
        return Err(HumanReviewError::MissingDecisionRationale(format!(
            "Review decision {:?} requires non-empty decision_rationale",
            review.decision
        )));
    }
    if let Some(rat) = &review.decision_rationale {
        validate_untrusted_text("decision_rationale", rat, limits.max_notes_chars, true)?;
    }

    review
        .bound_project_id
        .validate()
        .map_err(|e| HumanReviewError::InvalidBinding(e.to_string()))?;
    validate_sha256_hex(&review.bound_extraction_batch_sha256)?;
    validate_sha256_hex(&review.bound_reviewed_model_sha256)?;
    for (doc_id, digest) in &review.bound_source_document_hashes {
        doc_id
            .validate()
            .map_err(|e| HumanReviewError::InvalidBinding(e.to_string()))?;
        validate_sha256_hex(digest)?;
    }

    if review.field_decisions.len() > limits.max_field_decisions {
        return Err(HumanReviewError::LimitExceeded {
            count: review.field_decisions.len(),
            max: limits.max_field_decisions,
        });
    }

    let mut seen_targets = BTreeSet::new();
    for dec in &review.field_decisions {
        dec.extraction_item_id
            .validate()
            .map_err(|e| HumanReviewError::InvalidBinding(e.to_string()))?;
        if dec.field_path.trim().is_empty() || dec.field_path != dec.field_path.trim() {
            return Err(HumanReviewError::InvalidFieldDecision {
                extraction_item_id: dec.extraction_item_id.clone(),
                field_path: dec.field_path.clone(),
                reason: "field_path must be non-empty trimmed text".to_string(),
            });
        }
        validate_untrusted_text("field_path", &dec.field_path, limits.max_label_chars, false)?;
        if !seen_targets.insert((dec.extraction_item_id.clone(), dec.field_path.clone())) {
            return Err(HumanReviewError::DuplicateFieldDecision {
                extraction_item_id: dec.extraction_item_id.clone(),
                field_path: dec.field_path.clone(),
            });
        }
        if let Some(rat) = &dec.rationale {
            validate_untrusted_text(
                "field_decision.rationale",
                rat,
                limits.max_notes_chars,
                true,
            )?;
        }
        if let Some(ev_note) = &dec.evidence_note {
            validate_untrusted_text(
                "field_decision.evidence_note",
                ev_note,
                limits.max_notes_chars,
                true,
            )?;
        }
    }

    verify_review_batch_bindings(review, batch)
}

/// Verifies source document hashes and extraction batch canonical SHA-256 match `review`.
pub fn verify_review_batch_bindings(
    review: &HumanReviewRecord,
    batch: &ExtractionBatch,
) -> Result<(), HumanReviewError> {
    let expected_batch_sha = batch.canonical_sha256()?;
    if review.bound_extraction_batch_sha256 != expected_batch_sha {
        return Err(HumanReviewError::BatchMismatch(format!(
            "Review binds extraction batch SHA '{}', actual batch SHA is '{}'",
            review.bound_extraction_batch_sha256, expected_batch_sha
        )));
    }

    let actual_docs: BTreeMap<SourceDocumentId, String> = batch
        .source_documents
        .iter()
        .map(|d| (d.source_document_id.clone(), d.document_sha256.clone()))
        .collect();
    if review.bound_source_document_hashes != actual_docs {
        return Err(HumanReviewError::BatchMismatch(
            "bound_source_document_hashes do not match the extraction batch source documents"
                .to_string(),
        ));
    }

    Ok(())
}

/// Applies all human field decisions non-destructively onto a clone of `batch`.
///
/// Original extracted values, alternatives, and evidentiary citations are always preserved
/// for audit traceability.
pub fn apply_human_review_to_batch(
    batch: &ExtractionBatch,
    review: &HumanReviewRecord,
    limits: &ExtractionLimits,
) -> Result<ReviewApplicationResult, HumanReviewError> {
    validate_human_review_record(review, batch, limits)?;

    let mut resolved = batch.clone();
    let mut audit = Vec::new();
    let mut rejected_field_count = 0usize;

    for dec in &review.field_decisions {
        let outcome = apply_decision_to_batch_item(&mut resolved, dec, review)?;
        if matches!(dec.action, FieldReviewAction::RejectField) {
            rejected_field_count += 1;
        }
        audit.push(outcome);
    }

    Ok(ReviewApplicationResult {
        resolved_batch: resolved,
        applied_changes: audit,
        rejected_field_count,
    })
}

fn apply_decision_to_field<T: Clone + PartialEq + Serialize + DeserializeOwned>(
    field: &mut ExtractedField<T>,
    dec: &FieldReviewDecision,
    review: &HumanReviewRecord,
) -> Result<ReviewAuditChange, HumanReviewError> {
    let prev_status = field.status;
    let prev_value_json = field.value.as_ref().map(serde_json::to_value).transpose()?;

    let has_rationale = dec
        .rationale
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());

    let resulting_status = match &dec.action {
        FieldReviewAction::ConfirmProposed => {
            if prev_status == ExtractionStatus::Conflicting && !has_rationale {
                return Err(HumanReviewError::MissingDecisionRationale(format!(
                    "Resolving conflicting field ({}, '{}') requires rationale",
                    dec.extraction_item_id, dec.field_path
                )));
            }
            if field.value.is_none() {
                return Err(HumanReviewError::InvalidFieldDecision {
                    extraction_item_id: dec.extraction_item_id.clone(),
                    field_path: dec.field_path.clone(),
                    reason: "Cannot ConfirmProposed when field.value is None".to_string(),
                });
            }
            field.status = ExtractionStatus::ResolvedByHuman;
            ExtractionStatus::ResolvedByHuman
        }
        FieldReviewAction::SelectAlternative { alternative_index } => {
            if prev_status == ExtractionStatus::Conflicting && !has_rationale {
                return Err(HumanReviewError::MissingDecisionRationale(format!(
                    "Adjudicating conflicting field ({}, '{}') requires rationale",
                    dec.extraction_item_id, dec.field_path
                )));
            }
            let available = field.alternatives.len();
            let chosen = field
                .alternatives
                .get(*alternative_index)
                .cloned()
                .ok_or_else(|| HumanReviewError::InvalidAlternativeIndex {
                    extraction_item_id: dec.extraction_item_id.clone(),
                    field_path: dec.field_path.clone(),
                    index: *alternative_index,
                    available,
                })?;

            // Preserve any prior proposed value that differed from alternatives.
            if let Some(prev_val) = field.value.take() {
                if !field.alternatives.iter().any(|a| a.value == prev_val) {
                    field.alternatives.push(ExtractionAlternative {
                        value: prev_val,
                        evidence: field.evidence.clone(),
                        rationale: Some("Prior extracted proposal preserved on review".to_string()),
                        confidence_bps: field.confidence_bps,
                    });
                }
            }
            for ev in chosen.evidence {
                if !field.evidence.contains(&ev) {
                    field.evidence.push(ev);
                }
            }
            field.value = Some(chosen.value);
            field.status = ExtractionStatus::ResolvedByHuman;
            ExtractionStatus::ResolvedByHuman
        }
        FieldReviewAction::OverrideValue { replacement_value } => {
            if !has_rationale {
                return Err(HumanReviewError::MissingDecisionRationale(format!(
                    "Overriding field ({}, '{}') requires non-empty rationale",
                    dec.extraction_item_id, dec.field_path
                )));
            }
            let typed: T = serde_json::from_value(replacement_value.clone()).map_err(|e| {
                HumanReviewError::ReplacementTypeMismatch {
                    extraction_item_id: dec.extraction_item_id.clone(),
                    field_path: dec.field_path.clone(),
                    reason: e.to_string(),
                }
            })?;
            // Preserve prior extracted proposal inside `alternatives` so it is never lost.
            if let Some(prev_val) = field.value.take() {
                if prev_val != typed && !field.alternatives.iter().any(|a| a.value == prev_val) {
                    field.alternatives.push(ExtractionAlternative {
                        value: prev_val,
                        evidence: field.evidence.clone(),
                        rationale: Some(
                            "Original extracted proposal prior to human override".to_string(),
                        ),
                        confidence_bps: field.confidence_bps,
                    });
                }
            }
            field.value = Some(typed);
            field.status = ExtractionStatus::ResolvedByHuman;
            ExtractionStatus::ResolvedByHuman
        }
        FieldReviewAction::ConfirmNotApplicable => {
            if !has_rationale {
                return Err(HumanReviewError::MissingDecisionRationale(format!(
                    "ConfirmNotApplicable on ({}, '{}') requires rationale",
                    dec.extraction_item_id, dec.field_path
                )));
            }
            if let Some(prev_val) = field.value.take() {
                if !field.alternatives.iter().any(|a| a.value == prev_val) {
                    field.alternatives.push(ExtractionAlternative {
                        value: prev_val,
                        evidence: field.evidence.clone(),
                        rationale: Some("Original proposal marked N/A by human".to_string()),
                        confidence_bps: field.confidence_bps,
                    });
                }
            }
            field.status = ExtractionStatus::ResolvedByHuman;
            ExtractionStatus::ResolvedByHuman
        }
        FieldReviewAction::RejectField => {
            if !has_rationale {
                return Err(HumanReviewError::MissingDecisionRationale(format!(
                    "Rejecting field ({}, '{}') requires rationale",
                    dec.extraction_item_id, dec.field_path
                )));
            }
            field.status = ExtractionStatus::Conflicting;
            ExtractionStatus::Conflicting
        }
    };

    let audit_note = match &dec.rationale {
        Some(r) => format!(
            "[human_review:{} by {} @ {}] {}",
            review.review_id, review.reviewer.reviewer_id, dec.reviewed_at, r
        ),
        None => format!(
            "[human_review:{} by {} @ {}] confirmed",
            review.review_id, review.reviewer.reviewer_id, dec.reviewed_at
        ),
    };
    field.notes = Some(match &field.notes {
        Some(existing) => format!("{existing}\n{audit_note}"),
        None => audit_note,
    });

    let resulting_value_json = field.value.as_ref().map(serde_json::to_value).transpose()?;

    Ok(ReviewAuditChange {
        extraction_item_id: dec.extraction_item_id.clone(),
        field_path: dec.field_path.clone(),
        previous_status: prev_status,
        resulting_status,
        previous_value_json: prev_value_json,
        resulting_value_json,
        reviewer_id: review.reviewer.reviewer_id.clone(),
        reviewed_at: dec.reviewed_at,
        rationale: dec.rationale.clone(),
    })
}

fn apply_optional_field<T: Clone + PartialEq + Serialize + DeserializeOwned>(
    slot: &mut Option<ExtractedField<T>>,
    dec: &FieldReviewDecision,
    review: &HumanReviewRecord,
) -> Result<ReviewAuditChange, HumanReviewError> {
    if let Some(field) = slot.as_mut() {
        return apply_decision_to_field(field, dec, review);
    }
    if let FieldReviewAction::OverrideValue { .. } = &dec.action {
        let mut created = ExtractedField::missing("Supplied during human review");
        let change = apply_decision_to_field(&mut created, dec, review)?;
        *slot = Some(created);
        return Ok(change);
    }
    Err(HumanReviewError::InvalidFieldDecision {
        extraction_item_id: dec.extraction_item_id.clone(),
        field_path: dec.field_path.clone(),
        reason: "Optional field is absent in draft; only OverrideValue can populate it".to_string(),
    })
}

fn apply_decision_to_batch_item(
    batch: &mut ExtractionBatch,
    dec: &FieldReviewDecision,
    review: &HumanReviewRecord,
) -> Result<ReviewAuditChange, HumanReviewError> {
    if let Some(proj) = batch.project.as_mut() {
        if proj.extraction_item_id == dec.extraction_item_id {
            return match dec.field_path.as_str() {
                "project_code" => apply_decision_to_field(&mut proj.project_code, dec, review),
                "name" => apply_decision_to_field(&mut proj.name, dec, review),
                "description" => apply_optional_field(&mut proj.description, dec, review),
                "project_start" => apply_optional_field(&mut proj.project_start, dec, review),
                "planned_project_finish" => {
                    apply_optional_field(&mut proj.planned_project_finish, dec, review)
                }
                "data_date" => apply_optional_field(&mut proj.data_date, dec, review),
                "default_calendar_item_id" => {
                    apply_optional_field(&mut proj.default_calendar_item_id, dec, review)
                }
                "base_currency" => apply_decision_to_field(&mut proj.base_currency, dec, review),
                "time_zone" => apply_optional_field(&mut proj.time_zone, dec, review),
                "schedule_mode" => apply_decision_to_field(&mut proj.schedule_mode, dec, review),
                _ => Err(HumanReviewError::UnknownFieldTarget {
                    extraction_item_id: dec.extraction_item_id.clone(),
                    field_path: dec.field_path.clone(),
                }),
            };
        }
    }

    if let Some(wbs) = batch
        .wbs_elements
        .iter_mut()
        .find(|w| w.extraction_item_id == dec.extraction_item_id)
    {
        return match dec.field_path.as_str() {
            "wbs_code" => apply_decision_to_field(&mut wbs.wbs_code, dec, review),
            "name" => apply_decision_to_field(&mut wbs.name, dec, review),
            "parent_wbs_item_id" => apply_optional_field(&mut wbs.parent_wbs_item_id, dec, review),
            "display_order" => apply_decision_to_field(&mut wbs.display_order, dec, review),
            "description" => apply_optional_field(&mut wbs.description, dec, review),
            _ => Err(HumanReviewError::UnknownFieldTarget {
                extraction_item_id: dec.extraction_item_id.clone(),
                field_path: dec.field_path.clone(),
            }),
        };
    }

    if let Some(cal) = batch
        .calendars
        .iter_mut()
        .find(|c| c.extraction_item_id == dec.extraction_item_id)
    {
        return match dec.field_path.as_str() {
            "name" => apply_decision_to_field(&mut cal.name, dec, review),
            "calendar_type" => apply_decision_to_field(&mut cal.calendar_type, dec, review),
            "time_zone" => apply_decision_to_field(&mut cal.time_zone, dec, review),
            "default_working_week" => {
                apply_decision_to_field(&mut cal.default_working_week, dec, review)
            }
            _ => Err(HumanReviewError::UnknownFieldTarget {
                extraction_item_id: dec.extraction_item_id.clone(),
                field_path: dec.field_path.clone(),
            }),
        };
    }

    if let Some(res) = batch
        .resources
        .iter_mut()
        .find(|r| r.extraction_item_id == dec.extraction_item_id)
    {
        return match dec.field_path.as_str() {
            "resource_code" => apply_decision_to_field(&mut res.resource_code, dec, review),
            "name" => apply_decision_to_field(&mut res.name, dec, review),
            "resource_type" => apply_decision_to_field(&mut res.resource_type, dec, review),
            "unit_of_measure" => apply_decision_to_field(&mut res.unit_of_measure, dec, review),
            "default_cost_per_unit" => {
                apply_optional_field(&mut res.default_cost_per_unit, dec, review)
            }
            "calendar_item_id" => apply_optional_field(&mut res.calendar_item_id, dec, review),
            "cost_account_item_id" => {
                apply_optional_field(&mut res.cost_account_item_id, dec, review)
            }
            _ => Err(HumanReviewError::UnknownFieldTarget {
                extraction_item_id: dec.extraction_item_id.clone(),
                field_path: dec.field_path.clone(),
            }),
        };
    }

    if let Some(ca) = batch
        .cost_accounts
        .iter_mut()
        .find(|c| c.extraction_item_id == dec.extraction_item_id)
    {
        return match dec.field_path.as_str() {
            "account_code" => apply_decision_to_field(&mut ca.account_code, dec, review),
            "name" => apply_decision_to_field(&mut ca.name, dec, review),
            "parent_cost_account_item_id" => {
                apply_optional_field(&mut ca.parent_cost_account_item_id, dec, review)
            }
            "description" => apply_optional_field(&mut ca.description, dec, review),
            _ => Err(HumanReviewError::UnknownFieldTarget {
                extraction_item_id: dec.extraction_item_id.clone(),
                field_path: dec.field_path.clone(),
            }),
        };
    }

    if let Some(act) = batch
        .activities
        .iter_mut()
        .find(|a| a.extraction_item_id == dec.extraction_item_id)
    {
        return match dec.field_path.as_str() {
            "activity_code" => apply_decision_to_field(&mut act.activity_code, dec, review),
            "name" => apply_decision_to_field(&mut act.name, dec, review),
            "description" => apply_optional_field(&mut act.description, dec, review),
            "wbs_item_id" => apply_optional_field(&mut act.wbs_item_id, dec, review),
            "activity_type" => apply_decision_to_field(&mut act.activity_type, dec, review),
            "original_duration" => apply_decision_to_field(&mut act.original_duration, dec, review),
            "remaining_duration" => apply_optional_field(&mut act.remaining_duration, dec, review),
            "actual_duration" => apply_optional_field(&mut act.actual_duration, dec, review),
            "planned_start" => apply_optional_field(&mut act.planned_start, dec, review),
            "planned_finish" => apply_optional_field(&mut act.planned_finish, dec, review),
            "actual_start" => apply_optional_field(&mut act.actual_start, dec, review),
            "actual_finish" => apply_optional_field(&mut act.actual_finish, dec, review),
            "percent_complete" => apply_optional_field(&mut act.percent_complete, dec, review),
            "percent_complete_type" => {
                apply_optional_field(&mut act.percent_complete_type, dec, review)
            }
            "calendar_item_id" => apply_optional_field(&mut act.calendar_item_id, dec, review),
            "cost_account_item_id" => {
                apply_optional_field(&mut act.cost_account_item_id, dec, review)
            }
            "budgeted_cost" => apply_optional_field(&mut act.budgeted_cost, dec, review),
            "actual_cost" => apply_optional_field(&mut act.actual_cost, dec, review),
            "remaining_cost" => apply_optional_field(&mut act.remaining_cost, dec, review),
            "status" => apply_decision_to_field(&mut act.status, dec, review),
            _ => Err(HumanReviewError::UnknownFieldTarget {
                extraction_item_id: dec.extraction_item_id.clone(),
                field_path: dec.field_path.clone(),
            }),
        };
    }

    if let Some(dep) = batch
        .dependencies
        .iter_mut()
        .find(|d| d.extraction_item_id == dec.extraction_item_id)
    {
        return match dec.field_path.as_str() {
            "predecessor_activity_item_id" => {
                apply_decision_to_field(&mut dep.predecessor_activity_item_id, dec, review)
            }
            "successor_activity_item_id" => {
                apply_decision_to_field(&mut dep.successor_activity_item_id, dec, review)
            }
            "relationship_type" => apply_decision_to_field(&mut dep.relationship_type, dec, review),
            "lag" => apply_decision_to_field(&mut dep.lag, dec, review),
            "lag_calendar_basis" => {
                apply_decision_to_field(&mut dep.lag_calendar_basis, dec, review)
            }
            "lag_explicit_calendar_item_id" => {
                apply_optional_field(&mut dep.lag_explicit_calendar_item_id, dec, review)
            }
            _ => Err(HumanReviewError::UnknownFieldTarget {
                extraction_item_id: dec.extraction_item_id.clone(),
                field_path: dec.field_path.clone(),
            }),
        };
    }

    if let Some(asn) = batch
        .resource_assignments
        .iter_mut()
        .find(|a| a.extraction_item_id == dec.extraction_item_id)
    {
        return match dec.field_path.as_str() {
            "activity_item_id" => apply_decision_to_field(&mut asn.activity_item_id, dec, review),
            "resource_item_id" => apply_decision_to_field(&mut asn.resource_item_id, dec, review),
            "cost_account_item_id" => {
                apply_optional_field(&mut asn.cost_account_item_id, dec, review)
            }
            "planned_quantity" => apply_decision_to_field(&mut asn.planned_quantity, dec, review),
            "unit_of_measure" => apply_decision_to_field(&mut asn.unit_of_measure, dec, review),
            "unit_cost_override" => apply_optional_field(&mut asn.unit_cost_override, dec, review),
            "actual_quantity" => apply_optional_field(&mut asn.actual_quantity, dec, review),
            "remaining_quantity" => apply_optional_field(&mut asn.remaining_quantity, dec, review),
            "planned_cost" => apply_optional_field(&mut asn.planned_cost, dec, review),
            "actual_cost" => apply_optional_field(&mut asn.actual_cost, dec, review),
            "remaining_cost" => apply_optional_field(&mut asn.remaining_cost, dec, review),
            _ => Err(HumanReviewError::UnknownFieldTarget {
                extraction_item_id: dec.extraction_item_id.clone(),
                field_path: dec.field_path.clone(),
            }),
        };
    }

    if let Some(con) = batch
        .constraints
        .iter_mut()
        .find(|c| c.extraction_item_id == dec.extraction_item_id)
    {
        return match dec.field_path.as_str() {
            "scope" => apply_decision_to_field(&mut con.scope, dec, review),
            "activity_item_id" => apply_optional_field(&mut con.activity_item_id, dec, review),
            "constraint_type" => apply_decision_to_field(&mut con.constraint_type, dec, review),
            "strength" => apply_decision_to_field(&mut con.strength, dec, review),
            "constraint_date" => apply_optional_field(&mut con.constraint_date, dec, review),
            "rationale" => apply_optional_field(&mut con.rationale, dec, review),
            _ => Err(HumanReviewError::UnknownFieldTarget {
                extraction_item_id: dec.extraction_item_id.clone(),
                field_path: dec.field_path.clone(),
            }),
        };
    }

    Err(HumanReviewError::UnknownFieldTarget {
        extraction_item_id: dec.extraction_item_id.clone(),
        field_path: dec.field_path.clone(),
    })
}
