//! Deterministic validation of untrusted [`ExtractionBatch`] payloads.
//!
//! Surfaces blocking errors, uncertainties (`Inferred`, `Ambiguous`, `Illegible`,
//! `Missing`, `Conflicting`), provenance/index violations, missing currencies,
//! dangling draft item references, duplicate codes, invalid units, and invalid
//! durations without mutating or auto-guessing any extracted values.

use crate::cost::CurrencyCode;
use crate::extraction::{
    enforce_json_nesting_depth, ExtractedField, ExtractionBatch, ExtractionError, ExtractionStatus,
    ProposedDuration, ProposedMoney, MAX_CONFIDENCE_BPS,
};
use crate::extraction_provenance::{
    validate_evidence_reference, validate_source_document, validate_untrusted_text,
    EvidenceReference, ExtractionLimits, SourceDocumentDescriptor,
};
use crate::ids::{ExtractionItemId, SourceDocumentId};
use crate::resource_cost::traceable_unit_conversion_factor;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Severity level for an extraction validation diagnostic.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExtractionIssueSeverity {
    /// Prevents unattended materialization commitment or export until resolved.
    Blocking,
    /// Requires attention or verification note, but does not independently block validity.
    Warning,
    /// Informational provenance or audit note.
    Info,
}

/// Structured validation finding traced to a specific extraction item and field path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractionIssue {
    pub severity: ExtractionIssueSeverity,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_item_id: Option<ExtractionItemId>,
    pub field_path: String,
    pub message: String,
}

/// Deterministic summary of extraction validation findings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractionValidationReport {
    pub is_ready_for_materialization: bool,
    pub blocking_count: usize,
    pub warning_count: usize,
    pub info_count: usize,
    pub unresolved_field_count: usize,
    pub issues: Vec<ExtractionIssue>,
}

impl ExtractionValidationReport {
    /// Returns `true` when zero blocking validation issues were detected.
    pub fn is_valid(&self) -> bool {
        self.blocking_count == 0
    }
}

struct ValidationContext<'a> {
    limits: &'a ExtractionLimits,
    docs: BTreeMap<&'a SourceDocumentId, &'a SourceDocumentDescriptor>,
    issues: Vec<ExtractionIssue>,
    unresolved_field_count: usize,
}

impl<'a> ValidationContext<'a> {
    fn push(
        &mut self,
        severity: ExtractionIssueSeverity,
        code: impl Into<String>,
        extraction_item_id: Option<&ExtractionItemId>,
        field_path: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.issues.push(ExtractionIssue {
            severity,
            code: code.into(),
            extraction_item_id: extraction_item_id.cloned(),
            field_path: field_path.into(),
            message: message.into(),
        });
    }

    fn validate_evidence_slice(
        &mut self,
        item_id: Option<&ExtractionItemId>,
        field_path: &str,
        evidence: &[EvidenceReference],
    ) {
        if evidence.len() > self.limits.max_evidence_per_field {
            self.push(
                ExtractionIssueSeverity::Blocking,
                "EVIDENCE_LIMIT_EXCEEDED",
                item_id,
                field_path,
                format!(
                    "Evidence count {} exceeds configured limit {}",
                    evidence.len(),
                    self.limits.max_evidence_per_field
                ),
            );
        }
        for (idx, ev) in evidence.iter().enumerate() {
            let doc = self.docs.get(&ev.source_document_id).copied();
            if let Err(err) = validate_evidence_reference(ev, doc, self.limits) {
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "INVALID_EVIDENCE_PROVENANCE",
                    item_id,
                    format!("{field_path}.evidence[{idx}]"),
                    err.to_string(),
                );
            }
        }
    }

    fn check_field<T>(
        &mut self,
        item_id: Option<&ExtractionItemId>,
        field_path: &str,
        field: &ExtractedField<T>,
        is_required: bool,
    ) {
        if let Some(bps) = field.confidence_bps {
            if bps > MAX_CONFIDENCE_BPS {
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "INVALID_CONFIDENCE_BPS",
                    item_id,
                    format!("{field_path}.confidence_bps"),
                    format!("Confidence {bps} bps exceeds maximum {MAX_CONFIDENCE_BPS}"),
                );
            }
        }
        if let Some(notes) = &field.notes {
            if let Err(err) =
                validate_untrusted_text(field_path, notes, self.limits.max_notes_chars, true)
            {
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "INVALID_UNTRUSTED_TEXT",
                    item_id,
                    format!("{field_path}.notes"),
                    err.to_string(),
                );
            }
        }

        self.validate_evidence_slice(item_id, field_path, &field.evidence);

        if field.alternatives.len() > self.limits.max_alternatives_per_field {
            self.push(
                ExtractionIssueSeverity::Blocking,
                "ALTERNATIVES_LIMIT_EXCEEDED",
                item_id,
                format!("{field_path}.alternatives"),
                format!(
                    "Alternative count {} exceeds limit {}",
                    field.alternatives.len(),
                    self.limits.max_alternatives_per_field
                ),
            );
        }
        for (idx, alt) in field.alternatives.iter().enumerate() {
            if let Some(bps) = alt.confidence_bps {
                if bps > MAX_CONFIDENCE_BPS {
                    self.push(
                        ExtractionIssueSeverity::Blocking,
                        "INVALID_CONFIDENCE_BPS",
                        item_id,
                        format!("{field_path}.alternatives[{idx}].confidence_bps"),
                        format!("Confidence {bps} bps exceeds maximum {MAX_CONFIDENCE_BPS}"),
                    );
                }
            }
            if let Some(rationale) = &alt.rationale {
                if let Err(err) = validate_untrusted_text(
                    "alternative.rationale",
                    rationale,
                    self.limits.max_notes_chars,
                    true,
                ) {
                    self.push(
                        ExtractionIssueSeverity::Blocking,
                        "INVALID_UNTRUSTED_TEXT",
                        item_id,
                        format!("{field_path}.alternatives[{idx}].rationale"),
                        err.to_string(),
                    );
                }
            }
            self.validate_evidence_slice(
                item_id,
                &format!("{field_path}.alternatives[{idx}]"),
                &alt.evidence,
            );
        }

        match field.status {
            ExtractionStatus::Explicit => {
                if field.value.is_none() {
                    self.push(
                        ExtractionIssueSeverity::Blocking,
                        "EXPLICIT_FIELD_WITHOUT_VALUE",
                        item_id,
                        field_path,
                        "Explicitly extracted field is missing its value",
                    );
                }
                if field.evidence.is_empty() {
                    self.push(
                        ExtractionIssueSeverity::Blocking,
                        "EXPLICIT_FIELD_MISSING_EVIDENCE",
                        item_id,
                        field_path,
                        "Explicitly extracted field must retain at least one source evidence reference",
                    );
                }
            }
            ExtractionStatus::UserProvided | ExtractionStatus::ResolvedByHuman => {
                if field.value.is_none() && is_required {
                    self.push(
                        ExtractionIssueSeverity::Blocking,
                        "RESOLVED_FIELD_WITHOUT_VALUE",
                        item_id,
                        field_path,
                        "Human-resolved required field is missing a value",
                    );
                }
            }
            ExtractionStatus::Inferred => {
                self.unresolved_field_count += 1;
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "UNRESOLVED_INFERRED_FIELD",
                    item_id,
                    field_path,
                    "Inferred field requires explicit human verification before commitment",
                );
            }
            ExtractionStatus::Ambiguous => {
                self.unresolved_field_count += 1;
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "AMBIGUOUS_FIELD",
                    item_id,
                    field_path,
                    "Ambiguous extracted field has multiple interpretations requiring human selection",
                );
            }
            ExtractionStatus::Illegible => {
                self.unresolved_field_count += 1;
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "ILLEGIBLE_FIELD",
                    item_id,
                    field_path,
                    "Source document content was marked illegible and requires human entry",
                );
            }
            ExtractionStatus::Missing => {
                self.unresolved_field_count += 1;
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    if is_required {
                        "MISSING_REQUIRED_FIELD"
                    } else {
                        "MISSING_EXTRACTED_FIELD"
                    },
                    item_id,
                    field_path,
                    "Extracted field is marked missing and requires human input or confirmation",
                );
            }
            ExtractionStatus::Conflicting => {
                self.unresolved_field_count += 1;
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "CONFLICTING_FIELD",
                    item_id,
                    field_path,
                    "Conflicting extracted values require explicit human adjudication",
                );
            }
        }
    }

    fn check_non_empty_text_field(
        &mut self,
        item_id: Option<&ExtractionItemId>,
        field_path: &str,
        field: &ExtractedField<String>,
        is_required: bool,
        max_chars: usize,
        allow_newlines: bool,
    ) {
        self.check_field(item_id, field_path, field, is_required);
        if let Some(val) = &field.value {
            if val.trim().is_empty() {
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "EMPTY_EXTRACTED_TEXT",
                    item_id,
                    field_path,
                    "Extracted text value cannot be blank",
                );
            }
            if let Err(err) = validate_untrusted_text(field_path, val, max_chars, allow_newlines) {
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "INVALID_UNTRUSTED_TEXT",
                    item_id,
                    field_path,
                    err.to_string(),
                );
            }
        }
    }

    fn check_optional_text_field(
        &mut self,
        item_id: Option<&ExtractionItemId>,
        field_path: &str,
        field: Option<&ExtractedField<String>>,
        max_chars: usize,
        allow_newlines: bool,
    ) {
        let Some(f) = field else {
            return;
        };
        self.check_field(item_id, field_path, f, false);
        if let Some(val) = &f.value {
            if let Err(err) = validate_untrusted_text(field_path, val, max_chars, allow_newlines) {
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "INVALID_UNTRUSTED_TEXT",
                    item_id,
                    field_path,
                    err.to_string(),
                );
            }
        }
    }

    fn check_duration_field(
        &mut self,
        item_id: Option<&ExtractionItemId>,
        field_path: &str,
        field: &ExtractedField<ProposedDuration>,
        is_required: bool,
        allow_negative: bool,
    ) {
        self.check_field(item_id, field_path, field, is_required);
        if let Some(dur) = &field.value {
            let res = if allow_negative {
                dur.to_signed_duration().map(|_| ())
            } else {
                dur.to_schedule_duration().map(|_| ())
            };
            if let Err(err) = res {
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "INVALID_PROPOSED_DURATION",
                    item_id,
                    field_path,
                    err.to_string(),
                );
            }
        }
    }

    fn check_money_field(
        &mut self,
        item_id: Option<&ExtractionItemId>,
        field_path: &str,
        field: Option<&ExtractedField<ProposedMoney>>,
    ) {
        let Some(f) = field else {
            return;
        };
        self.check_field(item_id, field_path, f, false);
        if let Some(money) = &f.value {
            if money.amount.is_negative() {
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "NEGATIVE_EXTRACTED_COST",
                    item_id,
                    field_path,
                    format!(
                        "Extracted monetary amount '{}' cannot be negative",
                        money.amount
                    ),
                );
            }
            match &money.currency {
                Some(curr) => {
                    if let Err(err) = curr.validate() {
                        self.push(
                            ExtractionIssueSeverity::Blocking,
                            "INVALID_CURRENCY_CODE",
                            item_id,
                            field_path,
                            err.to_string(),
                        );
                    }
                }
                None => {
                    self.unresolved_field_count += 1;
                    self.push(
                        ExtractionIssueSeverity::Blocking,
                        "MISSING_CURRENCY",
                        item_id,
                        field_path,
                        "Extracted monetary amount lacks an explicit currency code",
                    );
                }
            }
        }
    }

    fn check_currency_field(
        &mut self,
        item_id: Option<&ExtractionItemId>,
        field_path: &str,
        field: &ExtractedField<CurrencyCode>,
    ) {
        self.check_field(item_id, field_path, field, true);
        if let Some(curr) = &field.value {
            if let Err(err) = curr.validate() {
                self.push(
                    ExtractionIssueSeverity::Blocking,
                    "INVALID_CURRENCY_CODE",
                    item_id,
                    field_path,
                    err.to_string(),
                );
            }
        }
    }
}

/// Validates an [`ExtractionBatch`] deterministically against provenance, epistemic,
/// referential, and unit/currency safety rules.
pub fn validate_extraction_batch(
    batch: &ExtractionBatch,
    limits: &ExtractionLimits,
) -> ExtractionValidationReport {
    let mut ctx = ValidationContext {
        limits,
        docs: BTreeMap::new(),
        issues: Vec::new(),
        unresolved_field_count: 0,
    };

    if batch.schema_version != crate::extraction::EXTRACTION_BATCH_SCHEMA_VERSION {
        ctx.push(
            ExtractionIssueSeverity::Blocking,
            "UNSUPPORTED_EXTRACTION_SCHEMA",
            None,
            "schema_version",
            format!(
                "Unsupported schema_version '{}'; expected '{}'",
                batch.schema_version,
                crate::extraction::EXTRACTION_BATCH_SCHEMA_VERSION
            ),
        );
    }

    if let Err(err) = batch.extraction_id.validate() {
        ctx.push(
            ExtractionIssueSeverity::Blocking,
            "INVALID_EXTRACTION_ID",
            None,
            "extraction_id",
            err.to_string(),
        );
    }

    if batch.extractor_name.trim().is_empty() {
        ctx.push(
            ExtractionIssueSeverity::Blocking,
            "INVALID_EXTRACTOR_NAME",
            None,
            "extractor_name",
            "extractor_name must be non-empty",
        );
    } else if let Err(err) = validate_untrusted_text(
        "extractor_name",
        &batch.extractor_name,
        limits.max_label_chars,
        false,
    ) {
        ctx.push(
            ExtractionIssueSeverity::Blocking,
            "INVALID_UNTRUSTED_TEXT",
            None,
            "extractor_name",
            err.to_string(),
        );
    }

    if let Some(ver) = &batch.extractor_version {
        if let Err(err) =
            validate_untrusted_text("extractor_version", ver, limits.max_label_chars, false)
        {
            ctx.push(
                ExtractionIssueSeverity::Blocking,
                "INVALID_UNTRUSTED_TEXT",
                None,
                "extractor_version",
                err.to_string(),
            );
        }
    }

    if let Err(ExtractionError::LimitExceeded {
        collection,
        count,
        max,
    }) = batch.check_collection_limits(limits)
    {
        ctx.push(
            ExtractionIssueSeverity::Blocking,
            "COLLECTION_LIMIT_EXCEEDED",
            None,
            collection.clone(),
            format!("Collection '{collection}' length {count} exceeds limit {max}"),
        );
    }

    if let Ok(json_str) = serde_json::to_string(batch) {
        if let Err(err) = enforce_json_nesting_depth(&json_str, limits.max_json_depth) {
            ctx.push(
                ExtractionIssueSeverity::Blocking,
                "JSON_DEPTH_EXCEEDED",
                None,
                "$",
                err.to_string(),
            );
        }
    }

    if batch.source_documents.is_empty() {
        ctx.push(
            ExtractionIssueSeverity::Blocking,
            "MISSING_SOURCE_DOCUMENTS",
            None,
            "source_documents",
            "Extraction batch must register at least one SourceDocumentDescriptor",
        );
    }

    for (idx, doc) in batch.source_documents.iter().enumerate() {
        let path = format!("source_documents[{idx}]");
        if let Err(err) = validate_source_document(doc, limits) {
            ctx.push(
                ExtractionIssueSeverity::Blocking,
                "INVALID_SOURCE_DOCUMENT",
                None,
                &path,
                err.to_string(),
            );
        }
        if ctx.docs.insert(&doc.source_document_id, doc).is_some() {
            ctx.push(
                ExtractionIssueSeverity::Blocking,
                "DUPLICATE_SOURCE_DOCUMENT_ID",
                None,
                path,
                format!("Duplicate source_document_id '{}'", doc.source_document_id),
            );
        } else if !doc.bytes_independently_verified {
            ctx.push(
                ExtractionIssueSeverity::Warning,
                "SOURCE_BYTES_NOT_INDEPENDENTLY_VERIFIED",
                None,
                format!("source_documents[{idx}].bytes_independently_verified"),
                format!(
                    "Document '{}' carries a declared SHA-256 without CEMP independent byte verification",
                    doc.source_document_id
                ),
            );
        }
    }

    let mut seen_item_ids: BTreeSet<ExtractionItemId> = BTreeSet::new();
    let mut register_item_id =
        |ctx: &mut ValidationContext<'_>, id: &ExtractionItemId, path: &str| {
            if let Err(err) = id.validate() {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "INVALID_EXTRACTION_ITEM_ID",
                    Some(id),
                    path,
                    err.to_string(),
                );
            }
            if !seen_item_ids.insert(id.clone()) {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "DUPLICATE_EXTRACTION_ITEM_ID",
                    Some(id),
                    path,
                    format!("Duplicate extraction_item_id '{id}' across extraction batch"),
                );
            }
        };

    let calendar_ids: BTreeSet<&ExtractionItemId> = batch
        .calendars
        .iter()
        .map(|c| &c.extraction_item_id)
        .collect();
    let wbs_ids: BTreeSet<&ExtractionItemId> = batch
        .wbs_elements
        .iter()
        .map(|w| &w.extraction_item_id)
        .collect();
    let cost_account_ids: BTreeSet<&ExtractionItemId> = batch
        .cost_accounts
        .iter()
        .map(|a| &a.extraction_item_id)
        .collect();
    let activity_ids: BTreeSet<&ExtractionItemId> = batch
        .activities
        .iter()
        .map(|a| &a.extraction_item_id)
        .collect();
    let resource_map: BTreeMap<&ExtractionItemId, &crate::extraction::ExtractedResourceDraft> =
        batch
            .resources
            .iter()
            .map(|r| (&r.extraction_item_id, r))
            .collect();

    if let Some(proj) = &batch.project {
        register_item_id(
            &mut ctx,
            &proj.extraction_item_id,
            "project.extraction_item_id",
        );
        ctx.check_non_empty_text_field(
            Some(&proj.extraction_item_id),
            "project.project_code",
            &proj.project_code,
            true,
            limits.max_label_chars,
            false,
        );
        ctx.check_non_empty_text_field(
            Some(&proj.extraction_item_id),
            "project.name",
            &proj.name,
            true,
            limits.max_label_chars,
            false,
        );
        ctx.check_optional_text_field(
            Some(&proj.extraction_item_id),
            "project.description",
            proj.description.as_ref(),
            limits.max_notes_chars,
            true,
        );
        if let Some(start) = &proj.project_start {
            ctx.check_field(
                Some(&proj.extraction_item_id),
                "project.project_start",
                start,
                false,
            );
        }
        if let Some(finish) = &proj.planned_project_finish {
            ctx.check_field(
                Some(&proj.extraction_item_id),
                "project.planned_project_finish",
                finish,
                false,
            );
        }
        if let Some(dd) = &proj.data_date {
            ctx.check_field(
                Some(&proj.extraction_item_id),
                "project.data_date",
                dd,
                false,
            );
        }
        if let Some(cal_ref) = &proj.default_calendar_item_id {
            ctx.check_field(
                Some(&proj.extraction_item_id),
                "project.default_calendar_item_id",
                cal_ref,
                false,
            );
            if let Some(cid) = &cal_ref.value {
                if !calendar_ids.contains(cid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_CALENDAR_REFERENCE",
                        Some(&proj.extraction_item_id),
                        "project.default_calendar_item_id",
                        format!("Project references unknown default calendar item '{cid}'"),
                    );
                }
            }
        }
        ctx.check_currency_field(
            Some(&proj.extraction_item_id),
            "project.base_currency",
            &proj.base_currency,
        );
        if let Some(tz) = &proj.time_zone {
            ctx.check_field(
                Some(&proj.extraction_item_id),
                "project.time_zone",
                tz,
                false,
            );
        }
        ctx.check_field(
            Some(&proj.extraction_item_id),
            "project.schedule_mode",
            &proj.schedule_mode,
            true,
        );
        for (idx, fx_field) in proj.exchange_rates.iter().enumerate() {
            ctx.check_field(
                Some(&proj.extraction_item_id),
                &format!("project.exchange_rates[{idx}]"),
                fx_field,
                true,
            );
        }
    } else {
        ctx.push(
            ExtractionIssueSeverity::Blocking,
            "MISSING_PROJECT_DRAFT",
            None,
            "project",
            "Extraction batch must include a project draft",
        );
    }

    let mut seen_wbs_codes = BTreeSet::new();
    let mut wbs_parents = BTreeMap::new();
    for (idx, wbs) in batch.wbs_elements.iter().enumerate() {
        let prefix = format!("wbs_elements[{idx}]");
        register_item_id(
            &mut ctx,
            &wbs.extraction_item_id,
            &format!("{prefix}.extraction_item_id"),
        );
        ctx.check_non_empty_text_field(
            Some(&wbs.extraction_item_id),
            &format!("{prefix}.wbs_code"),
            &wbs.wbs_code,
            true,
            limits.max_label_chars,
            false,
        );
        if let Some(code) = &wbs.wbs_code.value {
            if !seen_wbs_codes.insert(code.clone()) {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "DUPLICATE_WBS_CODE",
                    Some(&wbs.extraction_item_id),
                    format!("{prefix}.wbs_code"),
                    format!("Duplicate WBS code '{code}'"),
                );
            }
        }
        ctx.check_non_empty_text_field(
            Some(&wbs.extraction_item_id),
            &format!("{prefix}.name"),
            &wbs.name,
            true,
            limits.max_label_chars,
            false,
        );
        ctx.check_field(
            Some(&wbs.extraction_item_id),
            &format!("{prefix}.display_order"),
            &wbs.display_order,
            true,
        );
        ctx.check_optional_text_field(
            Some(&wbs.extraction_item_id),
            &format!("{prefix}.description"),
            wbs.description.as_ref(),
            limits.max_notes_chars,
            true,
        );
        if let Some(parent_ref) = &wbs.parent_wbs_item_id {
            ctx.check_field(
                Some(&wbs.extraction_item_id),
                &format!("{prefix}.parent_wbs_item_id"),
                parent_ref,
                false,
            );
            if let Some(pid) = &parent_ref.value {
                if !wbs_ids.contains(pid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_WBS_REFERENCE",
                        Some(&wbs.extraction_item_id),
                        format!("{prefix}.parent_wbs_item_id"),
                        format!("WBS parent item '{pid}' not found in batch"),
                    );
                } else {
                    wbs_parents.insert(&wbs.extraction_item_id, pid);
                }
            }
        }
    }

    for node in wbs_parents.keys() {
        let mut cursor = *node;
        let mut visited = BTreeSet::new();
        while let Some(next) = wbs_parents.get(cursor) {
            if !visited.insert(cursor) {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "WBS_CYCLE",
                    Some(node),
                    "wbs_elements",
                    format!("Cycle detected in extracted WBS hierarchy involving '{cursor}'"),
                );
                break;
            }
            cursor = *next;
        }
    }

    for (idx, cal) in batch.calendars.iter().enumerate() {
        let prefix = format!("calendars[{idx}]");
        register_item_id(
            &mut ctx,
            &cal.extraction_item_id,
            &format!("{prefix}.extraction_item_id"),
        );
        ctx.check_non_empty_text_field(
            Some(&cal.extraction_item_id),
            &format!("{prefix}.name"),
            &cal.name,
            true,
            limits.max_label_chars,
            false,
        );
        ctx.check_field(
            Some(&cal.extraction_item_id),
            &format!("{prefix}.calendar_type"),
            &cal.calendar_type,
            true,
        );
        ctx.check_field(
            Some(&cal.extraction_item_id),
            &format!("{prefix}.time_zone"),
            &cal.time_zone,
            true,
        );
        ctx.check_field(
            Some(&cal.extraction_item_id),
            &format!("{prefix}.default_working_week"),
            &cal.default_working_week,
            true,
        );
        for (h_idx, hol) in cal.holidays.iter().enumerate() {
            ctx.check_field(
                Some(&cal.extraction_item_id),
                &format!("{prefix}.holidays[{h_idx}]"),
                hol,
                true,
            );
        }
        for (e_idx, exc) in cal.exceptions.iter().enumerate() {
            ctx.check_field(
                Some(&cal.extraction_item_id),
                &format!("{prefix}.exceptions[{e_idx}]"),
                exc,
                true,
            );
        }
    }

    let mut seen_cost_codes = BTreeSet::new();
    for (idx, ca) in batch.cost_accounts.iter().enumerate() {
        let prefix = format!("cost_accounts[{idx}]");
        register_item_id(
            &mut ctx,
            &ca.extraction_item_id,
            &format!("{prefix}.extraction_item_id"),
        );
        ctx.check_non_empty_text_field(
            Some(&ca.extraction_item_id),
            &format!("{prefix}.account_code"),
            &ca.account_code,
            true,
            limits.max_label_chars,
            false,
        );
        if let Some(code) = &ca.account_code.value {
            if !seen_cost_codes.insert(code.clone()) {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "DUPLICATE_COST_ACCOUNT_CODE",
                    Some(&ca.extraction_item_id),
                    format!("{prefix}.account_code"),
                    format!("Duplicate cost account code '{code}'"),
                );
            }
        }
        ctx.check_non_empty_text_field(
            Some(&ca.extraction_item_id),
            &format!("{prefix}.name"),
            &ca.name,
            true,
            limits.max_label_chars,
            false,
        );
        ctx.check_optional_text_field(
            Some(&ca.extraction_item_id),
            &format!("{prefix}.description"),
            ca.description.as_ref(),
            limits.max_notes_chars,
            true,
        );
        if let Some(parent_ref) = &ca.parent_cost_account_item_id {
            ctx.check_field(
                Some(&ca.extraction_item_id),
                &format!("{prefix}.parent_cost_account_item_id"),
                parent_ref,
                false,
            );
            if let Some(pid) = &parent_ref.value {
                if !cost_account_ids.contains(pid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_COST_ACCOUNT_REFERENCE",
                        Some(&ca.extraction_item_id),
                        format!("{prefix}.parent_cost_account_item_id"),
                        format!("Unknown parent cost account '{pid}'"),
                    );
                }
            }
        }
    }

    let mut seen_resource_codes = BTreeSet::new();
    for (idx, res) in batch.resources.iter().enumerate() {
        let prefix = format!("resources[{idx}]");
        register_item_id(
            &mut ctx,
            &res.extraction_item_id,
            &format!("{prefix}.extraction_item_id"),
        );
        ctx.check_non_empty_text_field(
            Some(&res.extraction_item_id),
            &format!("{prefix}.resource_code"),
            &res.resource_code,
            true,
            limits.max_label_chars,
            false,
        );
        if let Some(code) = &res.resource_code.value {
            if !seen_resource_codes.insert(code.clone()) {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "DUPLICATE_RESOURCE_CODE",
                    Some(&res.extraction_item_id),
                    format!("{prefix}.resource_code"),
                    format!("Duplicate resource code '{code}'"),
                );
            }
        }
        ctx.check_non_empty_text_field(
            Some(&res.extraction_item_id),
            &format!("{prefix}.name"),
            &res.name,
            true,
            limits.max_label_chars,
            false,
        );
        ctx.check_field(
            Some(&res.extraction_item_id),
            &format!("{prefix}.resource_type"),
            &res.resource_type,
            true,
        );
        ctx.check_field(
            Some(&res.extraction_item_id),
            &format!("{prefix}.unit_of_measure"),
            &res.unit_of_measure,
            true,
        );
        ctx.check_money_field(
            Some(&res.extraction_item_id),
            &format!("{prefix}.default_cost_per_unit"),
            res.default_cost_per_unit.as_ref(),
        );
        if let Some(cal_ref) = &res.calendar_item_id {
            ctx.check_field(
                Some(&res.extraction_item_id),
                &format!("{prefix}.calendar_item_id"),
                cal_ref,
                false,
            );
            if let Some(cid) = &cal_ref.value {
                if !calendar_ids.contains(cid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_CALENDAR_REFERENCE",
                        Some(&res.extraction_item_id),
                        format!("{prefix}.calendar_item_id"),
                        format!("Resource references unknown calendar '{cid}'"),
                    );
                }
            }
        }
        if let Some(ca_ref) = &res.cost_account_item_id {
            ctx.check_field(
                Some(&res.extraction_item_id),
                &format!("{prefix}.cost_account_item_id"),
                ca_ref,
                false,
            );
            if let Some(cid) = &ca_ref.value {
                if !cost_account_ids.contains(cid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_COST_ACCOUNT_REFERENCE",
                        Some(&res.extraction_item_id),
                        format!("{prefix}.cost_account_item_id"),
                        format!("Resource references unknown cost account '{cid}'"),
                    );
                }
            }
        }
    }

    if batch.activities.is_empty() {
        ctx.push(
            ExtractionIssueSeverity::Blocking,
            "NO_ACTIVITIES_EXTRACTED",
            None,
            "activities",
            "Extraction batch contains no activities",
        );
    }

    let mut seen_activity_codes = BTreeSet::new();
    for (idx, act) in batch.activities.iter().enumerate() {
        let prefix = format!("activities[{idx}]");
        register_item_id(
            &mut ctx,
            &act.extraction_item_id,
            &format!("{prefix}.extraction_item_id"),
        );
        ctx.check_non_empty_text_field(
            Some(&act.extraction_item_id),
            &format!("{prefix}.activity_code"),
            &act.activity_code,
            true,
            limits.max_label_chars,
            false,
        );
        if let Some(code) = &act.activity_code.value {
            if !seen_activity_codes.insert(code.clone()) {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "DUPLICATE_ACTIVITY_CODE",
                    Some(&act.extraction_item_id),
                    format!("{prefix}.activity_code"),
                    format!("Duplicate extracted activity_code '{code}'"),
                );
            }
        }
        ctx.check_non_empty_text_field(
            Some(&act.extraction_item_id),
            &format!("{prefix}.name"),
            &act.name,
            true,
            limits.max_label_chars,
            false,
        );
        ctx.check_optional_text_field(
            Some(&act.extraction_item_id),
            &format!("{prefix}.description"),
            act.description.as_ref(),
            limits.max_notes_chars,
            true,
        );
        if let Some(wbs_ref) = &act.wbs_item_id {
            ctx.check_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.wbs_item_id"),
                wbs_ref,
                false,
            );
            if let Some(wid) = &wbs_ref.value {
                if !wbs_ids.contains(wid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_WBS_REFERENCE",
                        Some(&act.extraction_item_id),
                        format!("{prefix}.wbs_item_id"),
                        format!("Activity references unknown WBS item '{wid}'"),
                    );
                }
            }
        }
        ctx.check_field(
            Some(&act.extraction_item_id),
            &format!("{prefix}.activity_type"),
            &act.activity_type,
            true,
        );
        ctx.check_duration_field(
            Some(&act.extraction_item_id),
            &format!("{prefix}.original_duration"),
            &act.original_duration,
            true,
            false,
        );
        if let Some(rem) = &act.remaining_duration {
            ctx.check_duration_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.remaining_duration"),
                rem,
                false,
                false,
            );
        }
        if let Some(actual) = &act.actual_duration {
            ctx.check_duration_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.actual_duration"),
                actual,
                false,
                false,
            );
        }
        if let Some(ps) = &act.planned_start {
            ctx.check_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.planned_start"),
                ps,
                false,
            );
        }
        if let Some(pf) = &act.planned_finish {
            ctx.check_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.planned_finish"),
                pf,
                false,
            );
        }
        if let Some(acts) = &act.actual_start {
            ctx.check_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.actual_start"),
                acts,
                false,
            );
        }
        if let Some(actf) = &act.actual_finish {
            ctx.check_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.actual_finish"),
                actf,
                false,
            );
        }
        if let Some(pct_type) = &act.percent_complete_type {
            ctx.check_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.percent_complete_type"),
                pct_type,
                false,
            );
        }
        if let Some(pct) = &act.percent_complete {
            ctx.check_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.percent_complete"),
                pct,
                false,
            );
            if let Some(v) = pct.value {
                if !v.is_within_bounds() {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "INVALID_PERCENT_COMPLETE",
                        Some(&act.extraction_item_id),
                        format!("{prefix}.percent_complete"),
                        format!("Percent complete '{}' must be in 0..=100", v.0),
                    );
                }
            }
        }
        if let Some(cal_ref) = &act.calendar_item_id {
            ctx.check_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.calendar_item_id"),
                cal_ref,
                false,
            );
            if let Some(cid) = &cal_ref.value {
                if !calendar_ids.contains(cid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_CALENDAR_REFERENCE",
                        Some(&act.extraction_item_id),
                        format!("{prefix}.calendar_item_id"),
                        format!("Activity references unknown calendar item '{cid}'"),
                    );
                }
            }
        }
        if let Some(ca_ref) = &act.cost_account_item_id {
            ctx.check_field(
                Some(&act.extraction_item_id),
                &format!("{prefix}.cost_account_item_id"),
                ca_ref,
                false,
            );
            if let Some(cid) = &ca_ref.value {
                if !cost_account_ids.contains(cid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_COST_ACCOUNT_REFERENCE",
                        Some(&act.extraction_item_id),
                        format!("{prefix}.cost_account_item_id"),
                        format!("Activity references unknown cost account item '{cid}'"),
                    );
                }
            }
        }
        ctx.check_money_field(
            Some(&act.extraction_item_id),
            &format!("{prefix}.budgeted_cost"),
            act.budgeted_cost.as_ref(),
        );
        ctx.check_money_field(
            Some(&act.extraction_item_id),
            &format!("{prefix}.actual_cost"),
            act.actual_cost.as_ref(),
        );
        ctx.check_money_field(
            Some(&act.extraction_item_id),
            &format!("{prefix}.remaining_cost"),
            act.remaining_cost.as_ref(),
        );
        ctx.check_field(
            Some(&act.extraction_item_id),
            &format!("{prefix}.status"),
            &act.status,
            true,
        );
        for (n_idx, note) in act.external_cpm_notes.iter().enumerate() {
            ctx.validate_evidence_slice(
                Some(&act.extraction_item_id),
                &format!("{prefix}.external_cpm_notes[{n_idx}]"),
                &note.evidence,
            );
        }
    }

    for (idx, dep) in batch.dependencies.iter().enumerate() {
        let prefix = format!("dependencies[{idx}]");
        register_item_id(
            &mut ctx,
            &dep.extraction_item_id,
            &format!("{prefix}.extraction_item_id"),
        );
        ctx.check_field(
            Some(&dep.extraction_item_id),
            &format!("{prefix}.predecessor_activity_item_id"),
            &dep.predecessor_activity_item_id,
            true,
        );
        ctx.check_field(
            Some(&dep.extraction_item_id),
            &format!("{prefix}.successor_activity_item_id"),
            &dep.successor_activity_item_id,
            true,
        );
        if let Some(pred) = &dep.predecessor_activity_item_id.value {
            if !activity_ids.contains(pred) {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "UNKNOWN_PREDECESSOR_ACTIVITY",
                    Some(&dep.extraction_item_id),
                    format!("{prefix}.predecessor_activity_item_id"),
                    format!("Unknown predecessor activity item '{pred}'"),
                );
            }
        }
        if let Some(succ) = &dep.successor_activity_item_id.value {
            if !activity_ids.contains(succ) {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "UNKNOWN_SUCCESSOR_ACTIVITY",
                    Some(&dep.extraction_item_id),
                    format!("{prefix}.successor_activity_item_id"),
                    format!("Unknown successor activity item '{succ}'"),
                );
            }
        }
        if let (Some(pred), Some(succ)) = (
            &dep.predecessor_activity_item_id.value,
            &dep.successor_activity_item_id.value,
        ) {
            if pred == succ {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "SELF_DEPENDENCY",
                    Some(&dep.extraction_item_id),
                    prefix.clone(),
                    format!("Activity '{pred}' cannot depend on itself"),
                );
            }
        }
        ctx.check_field(
            Some(&dep.extraction_item_id),
            &format!("{prefix}.relationship_type"),
            &dep.relationship_type,
            true,
        );
        ctx.check_duration_field(
            Some(&dep.extraction_item_id),
            &format!("{prefix}.lag"),
            &dep.lag,
            true,
            true,
        );
        ctx.check_field(
            Some(&dep.extraction_item_id),
            &format!("{prefix}.lag_calendar_basis"),
            &dep.lag_calendar_basis,
            true,
        );
        if let Some(explicit_cal_ref) = &dep.lag_explicit_calendar_item_id {
            ctx.check_field(
                Some(&dep.extraction_item_id),
                &format!("{prefix}.lag_explicit_calendar_item_id"),
                explicit_cal_ref,
                false,
            );
            if let Some(cid) = &explicit_cal_ref.value {
                if !calendar_ids.contains(cid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_CALENDAR_REFERENCE",
                        Some(&dep.extraction_item_id),
                        format!("{prefix}.lag_explicit_calendar_item_id"),
                        format!("Dependency lag references unknown calendar item '{cid}'"),
                    );
                }
            }
        }
    }

    for (idx, asn) in batch.resource_assignments.iter().enumerate() {
        let prefix = format!("resource_assignments[{idx}]");
        register_item_id(
            &mut ctx,
            &asn.extraction_item_id,
            &format!("{prefix}.extraction_item_id"),
        );
        ctx.check_field(
            Some(&asn.extraction_item_id),
            &format!("{prefix}.activity_item_id"),
            &asn.activity_item_id,
            true,
        );
        ctx.check_field(
            Some(&asn.extraction_item_id),
            &format!("{prefix}.resource_item_id"),
            &asn.resource_item_id,
            true,
        );
        if let Some(aid) = &asn.activity_item_id.value {
            if !activity_ids.contains(aid) {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "UNKNOWN_ACTIVITY_REFERENCE",
                    Some(&asn.extraction_item_id),
                    format!("{prefix}.activity_item_id"),
                    format!("Assignment references unknown activity item '{aid}'"),
                );
            }
        }
        let resolved_res = asn.resource_item_id.value.as_ref().and_then(|rid| {
            let found = resource_map.get(rid).copied();
            if found.is_none() {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "UNKNOWN_RESOURCE_REFERENCE",
                    Some(&asn.extraction_item_id),
                    format!("{prefix}.resource_item_id"),
                    format!("Assignment references unknown resource item '{rid}'"),
                );
            }
            found
        });
        ctx.check_field(
            Some(&asn.extraction_item_id),
            &format!("{prefix}.planned_quantity"),
            &asn.planned_quantity,
            true,
        );
        if let Some(q) = asn.planned_quantity.value {
            if q.is_negative() {
                ctx.push(
                    ExtractionIssueSeverity::Blocking,
                    "NEGATIVE_QUANTITY",
                    Some(&asn.extraction_item_id),
                    format!("{prefix}.planned_quantity"),
                    format!("Planned quantity '{q}' cannot be negative"),
                );
            }
        }
        ctx.check_field(
            Some(&asn.extraction_item_id),
            &format!("{prefix}.unit_of_measure"),
            &asn.unit_of_measure,
            true,
        );
        if let Some(ca_ref) = &asn.cost_account_item_id {
            ctx.check_field(
                Some(&asn.extraction_item_id),
                &format!("{prefix}.cost_account_item_id"),
                ca_ref,
                false,
            );
            if let Some(cid) = &ca_ref.value {
                if !cost_account_ids.contains(cid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_COST_ACCOUNT_REFERENCE",
                        Some(&asn.extraction_item_id),
                        format!("{prefix}.cost_account_item_id"),
                        format!("Assignment references unknown cost account '{cid}'"),
                    );
                }
            }
        }
        if let Some(aq) = &asn.actual_quantity {
            ctx.check_field(
                Some(&asn.extraction_item_id),
                &format!("{prefix}.actual_quantity"),
                aq,
                false,
            );
            if let Some(q) = aq.value {
                if q.is_negative() {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "NEGATIVE_QUANTITY",
                        Some(&asn.extraction_item_id),
                        format!("{prefix}.actual_quantity"),
                        format!("Actual quantity '{q}' cannot be negative"),
                    );
                }
            }
        }
        if let Some(rq) = &asn.remaining_quantity {
            ctx.check_field(
                Some(&asn.extraction_item_id),
                &format!("{prefix}.remaining_quantity"),
                rq,
                false,
            );
            if let Some(q) = rq.value {
                if q.is_negative() {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "NEGATIVE_QUANTITY",
                        Some(&asn.extraction_item_id),
                        format!("{prefix}.remaining_quantity"),
                        format!("Remaining quantity '{q}' cannot be negative"),
                    );
                }
            }
        }
        if let (Some(asn_unit), Some(res)) = (&asn.unit_of_measure.value, resolved_res) {
            if let Some(res_unit) = &res.unit_of_measure.value {
                if traceable_unit_conversion_factor(asn_unit, res_unit).is_none() {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "RESOURCE_UNIT_MISMATCH",
                        Some(&asn.extraction_item_id),
                        format!("{prefix}.unit_of_measure"),
                        format!(
                            "Assignment unit {:?} is incompatible with resource unit {:?}",
                            asn_unit, res_unit
                        ),
                    );
                }
            }
        }
        ctx.check_money_field(
            Some(&asn.extraction_item_id),
            &format!("{prefix}.unit_cost_override"),
            asn.unit_cost_override.as_ref(),
        );
        ctx.check_money_field(
            Some(&asn.extraction_item_id),
            &format!("{prefix}.planned_cost"),
            asn.planned_cost.as_ref(),
        );
        ctx.check_money_field(
            Some(&asn.extraction_item_id),
            &format!("{prefix}.actual_cost"),
            asn.actual_cost.as_ref(),
        );
        ctx.check_money_field(
            Some(&asn.extraction_item_id),
            &format!("{prefix}.remaining_cost"),
            asn.remaining_cost.as_ref(),
        );
    }

    for (idx, con) in batch.constraints.iter().enumerate() {
        let prefix = format!("constraints[{idx}]");
        register_item_id(
            &mut ctx,
            &con.extraction_item_id,
            &format!("{prefix}.extraction_item_id"),
        );
        ctx.check_field(
            Some(&con.extraction_item_id),
            &format!("{prefix}.scope"),
            &con.scope,
            true,
        );
        if let Some(act_ref) = &con.activity_item_id {
            ctx.check_field(
                Some(&con.extraction_item_id),
                &format!("{prefix}.activity_item_id"),
                act_ref,
                false,
            );
            if let Some(aid) = &act_ref.value {
                if !activity_ids.contains(aid) {
                    ctx.push(
                        ExtractionIssueSeverity::Blocking,
                        "UNKNOWN_ACTIVITY_REFERENCE",
                        Some(&con.extraction_item_id),
                        format!("{prefix}.activity_item_id"),
                        format!("Constraint references unknown activity item '{aid}'"),
                    );
                }
            }
        } else if con.scope.value == Some(crate::extraction::ExtractedConstraintScope::Activity) {
            ctx.push(
                ExtractionIssueSeverity::Blocking,
                "MISSING_CONSTRAINT_ACTIVITY",
                Some(&con.extraction_item_id),
                format!("{prefix}.activity_item_id"),
                "Activity-scoped constraint must specify activity_item_id",
            );
        }
        ctx.check_field(
            Some(&con.extraction_item_id),
            &format!("{prefix}.constraint_type"),
            &con.constraint_type,
            true,
        );
        ctx.check_field(
            Some(&con.extraction_item_id),
            &format!("{prefix}.strength"),
            &con.strength,
            true,
        );
        if let Some(cd) = &con.constraint_date {
            ctx.check_field(
                Some(&con.extraction_item_id),
                &format!("{prefix}.constraint_date"),
                cd,
                false,
            );
        }
        ctx.check_optional_text_field(
            Some(&con.extraction_item_id),
            &format!("{prefix}.rationale"),
            con.rationale.as_ref(),
            limits.max_notes_chars,
            true,
        );
    }

    ctx.issues.sort();

    let blocking_count = ctx
        .issues
        .iter()
        .filter(|i| i.severity == ExtractionIssueSeverity::Blocking)
        .count();
    let warning_count = ctx
        .issues
        .iter()
        .filter(|i| i.severity == ExtractionIssueSeverity::Warning)
        .count();
    let info_count = ctx
        .issues
        .iter()
        .filter(|i| i.severity == ExtractionIssueSeverity::Info)
        .count();

    ExtractionValidationReport {
        is_ready_for_materialization: blocking_count == 0,
        blocking_count,
        warning_count,
        info_count,
        unresolved_field_count: ctx.unresolved_field_count,
        issues: ctx.issues,
    }
}
