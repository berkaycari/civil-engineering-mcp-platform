//! Controlled deterministic materialization of validated/reviewed extraction drafts
//! into canonical [`ScheduleModel`] instances and human-review export eligibility checks.
//!
//! Authority boundary:
//! - Extraction proposals never populate [`crate::result::ScheduleCalculationResult`].
//! - External PDF CPM figures stay in [`SourceProvenance::external_reference_notes`].
//! - Unresolved uncertainty blocks commitment and export rather than guessing defaults.
//! - Final export remains blocked until an explicit [`HumanReviewRecord`] is cryptographically
//!   bound to the exact reviewed model revision and source document SHA-256 hashes.

use crate::activity::{Activity, ActivityStatus, PercentCompleteType};
use crate::calendar::Calendar;
use crate::constraints::{ConstraintScope, ScheduleConstraint};
use crate::cost::{CostAccount, CurrencyCode};
use crate::dependency::{Dependency, LagCalendarBasis};
use crate::extraction::{
    proposed_money_to_cost_amount, ExtractedConstraintScope, ExtractedField, ExtractionBatch,
    ExtractionError,
};
use crate::extraction_provenance::{
    validate_sha256_hex, EvidenceReference, ExtractionLimits, SourceDocumentDescriptor,
};
use crate::extraction_validation::{validate_extraction_batch, ExtractionValidationReport};
use crate::human_review::{
    apply_human_review_to_batch, validate_human_review_record, FieldReviewAction, HumanReviewError,
    HumanReviewRecord, ReviewApplicationResult,
};
use crate::ids::{
    ActivityId, CalendarId, ConstraintId, CostAccountId, DependencyId, ExtractionItemId, ProjectId,
    ResourceAssignmentId, ResourceId, SourceDocumentId, WbsId, MAX_SCHEDULE_ID_LENGTH,
};
use crate::project::Project;
use crate::resource::{Resource, ResourceAssignment};
use crate::schema::{
    ArtifactProvenanceRef, CempRevisionBinding, ScheduleAuthorityStatus, ScheduleModel,
    SourceProvenance, SCHEDULE_MODEL_SCHEMA_VERSION,
};
use crate::validation::ValidationReport;
use crate::wbs::WbsElement;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Configuration governing deterministic draft materialization into [`ScheduleModel`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterializationConfig {
    pub project_id: ProjectId,
    pub revision_number: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_version: Option<String>,
    #[serde(default)]
    pub limits: ExtractionLimits,
}

/// Deterministic mapping from batch [`ExtractionItemId`]s to canonical M7.1 entity IDs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterializedIdMap {
    pub wbs: BTreeMap<ExtractionItemId, WbsId>,
    pub calendars: BTreeMap<ExtractionItemId, CalendarId>,
    pub resources: BTreeMap<ExtractionItemId, ResourceId>,
    pub cost_accounts: BTreeMap<ExtractionItemId, CostAccountId>,
    pub activities: BTreeMap<ExtractionItemId, ActivityId>,
    pub dependencies: BTreeMap<ExtractionItemId, DependencyId>,
    pub resource_assignments: BTreeMap<ExtractionItemId, ResourceAssignmentId>,
    pub constraints: BTreeMap<ExtractionItemId, ConstraintId>,
}

/// Outcome state returned by [`materialize_extraction_draft`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MaterializationStatus {
    /// Draft materialized into a structurally valid canonical [`ScheduleModel`].
    MaterializedValid,
    /// Review validation/application failed before materialization.
    BlockedReviewError,
    /// Extraction batch has unresolved uncertainties or blocking schema/provenance issues.
    BlockedUnresolvedExtraction,
    /// Draft converted to a model, but canonical M7.1 `validate_strict` failed (e.g. DAG cycle).
    BlockedInvalidScheduleModel,
}

/// Full audit report produced by [`materialize_extraction_draft`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterializationReport {
    pub status: MaterializationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ScheduleModel>,
    pub id_map: MaterializedIdMap,
    pub extraction_validation: ExtractionValidationReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_validation: Option<ValidationReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_application: Option<ReviewApplicationResult>,
    #[serde(default)]
    pub diagnostics: Vec<String>,
}

/// Mandatory export gate outcome enforced prior to final downstream export.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExportEligibilityStatus {
    /// No valid approving [`HumanReviewRecord`] was supplied (or review rejected/returned draft).
    BlockedMissingReview,
    /// Extraction payload still contains unresolved, ambiguous, conflicting, or missing fields.
    BlockedUnresolvedExtraction,
    /// Canonical [`ScheduleModel`] failed M7.1 strict domain validation.
    BlockedInvalidScheduleModel,
    /// Review signature no longer matches the current model hash, revision, or project identity.
    BlockedStaleApproval,
    /// Source document SHA-256 digests mismatch between document/batch, model provenance, and review.
    BlockedProvenanceMismatch,
    /// Extraction is resolved, model is valid, provenance matches, and human approval is verified.
    EligibleForExport,
}

/// Deterministic export eligibility evaluation report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportEligibilityReport {
    pub status: ExportEligibilityStatus,
    pub is_eligible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_sha256: Option<String>,
    #[serde(default)]
    pub blocking_reasons: Vec<String>,
}

fn deterministic_canonical_id_str(prefix: &str, item_id: &ExtractionItemId) -> String {
    let candidate = format!("{prefix}-{}", item_id.as_str());
    if candidate.len() <= MAX_SCHEDULE_ID_LENGTH {
        return candidate;
    }
    let digest = hex::encode(Sha256::digest(item_id.as_str().as_bytes()));
    format!("{prefix}-{}", &digest[..32])
}

fn primary_doc_for_item<'a>(
    batch: &'a ExtractionBatch,
    evidence: &[&Vec<EvidenceReference>],
) -> Option<&'a SourceDocumentDescriptor> {
    for list in evidence {
        if let Some(first) = list.first() {
            if let Some(doc) = batch
                .source_documents
                .iter()
                .find(|d| d.source_document_id == first.source_document_id)
            {
                return Some(doc);
            }
        }
    }
    batch.source_documents.first()
}

fn collect_field_provenance(
    pairs: Vec<(&str, &Vec<EvidenceReference>)>,
) -> BTreeMap<String, Vec<EvidenceReference>> {
    let mut map = BTreeMap::new();
    for (name, ev) in pairs {
        if !ev.is_empty() {
            map.insert(name.to_string(), ev.clone());
        }
    }
    map
}

fn req_val<'a, T>(
    field: &'a ExtractedField<T>,
    diagnostics: &mut Vec<String>,
    label: &str,
) -> Option<&'a T> {
    match &field.value {
        Some(v) => Some(v),
        None => {
            diagnostics.push(format!("Required extracted value missing for '{label}'"));
            None
        }
    }
}

/// Materializes a canonical [`ScheduleModel`] deterministically from an [`ExtractionBatch`]
/// and an optional [`HumanReviewRecord`].
///
/// AI-extracted fields remain untrusted drafts unless resolved; missing durations, dates,
/// or currencies are never guessed or invented.
pub fn materialize_extraction_draft(
    batch: &ExtractionBatch,
    review: Option<&HumanReviewRecord>,
    config: &MaterializationConfig,
) -> MaterializationReport {
    let mut diagnostics = Vec::new();
    let mut id_map = MaterializedIdMap::default();

    let (effective_batch, review_application) = match review {
        Some(rev) => {
            if rev.bound_project_id != config.project_id {
                diagnostics.push(format!(
                    "Review bound_project_id '{}' differs from config project_id '{}'",
                    rev.bound_project_id, config.project_id
                ));
                let val_report = validate_extraction_batch(batch, &config.limits);
                return MaterializationReport {
                    status: MaterializationStatus::BlockedReviewError,
                    model: None,
                    id_map,
                    extraction_validation: val_report,
                    model_validation: None,
                    review_application: None,
                    diagnostics,
                };
            }
            if rev.bound_schedule_revision != config.revision_number {
                diagnostics.push(format!(
                    "Review bound_schedule_revision {} differs from config revision_number {}",
                    rev.bound_schedule_revision, config.revision_number
                ));
                let val_report = validate_extraction_batch(batch, &config.limits);
                return MaterializationReport {
                    status: MaterializationStatus::BlockedReviewError,
                    model: None,
                    id_map,
                    extraction_validation: val_report,
                    model_validation: None,
                    review_application: None,
                    diagnostics,
                };
            }
            match apply_human_review_to_batch(batch, rev, &config.limits) {
                Ok(app) => (app.resolved_batch.clone(), Some(app)),
                Err(err) => {
                    diagnostics.push(format!("Human review application error: {err}"));
                    let val_report = validate_extraction_batch(batch, &config.limits);
                    return MaterializationReport {
                        status: MaterializationStatus::BlockedReviewError,
                        model: None,
                        id_map,
                        extraction_validation: val_report,
                        model_validation: None,
                        review_application: None,
                        diagnostics,
                    };
                }
            }
        }
        None => (batch.clone(), None),
    };

    let extraction_validation = validate_extraction_batch(&effective_batch, &config.limits);
    if !extraction_validation.is_valid() || extraction_validation.unresolved_field_count > 0 {
        diagnostics.push(format!(
            "Extraction batch blocked: {} blocking issue(s), {} unresolved field(s)",
            extraction_validation.blocking_count, extraction_validation.unresolved_field_count
        ));
        return MaterializationReport {
            status: MaterializationStatus::BlockedUnresolvedExtraction,
            model: None,
            id_map,
            extraction_validation,
            model_validation: None,
            review_application,
            diagnostics,
        };
    }

    let Some(proj_draft) = &effective_batch.project else {
        diagnostics.push("Missing project draft".to_string());
        return MaterializationReport {
            status: MaterializationStatus::BlockedUnresolvedExtraction,
            model: None,
            id_map,
            extraction_validation,
            model_validation: None,
            review_application,
            diagnostics,
        };
    };

    for w in &effective_batch.wbs_elements {
        let id = match &w.proposed_wbs_id {
            Some(v) => v.clone(),
            None => WbsId::new(deterministic_canonical_id_str("wbs", &w.extraction_item_id))
                .expect("deterministic WBS ID satisfies ScheduleId rules"),
        };
        id_map.wbs.insert(w.extraction_item_id.clone(), id);
    }
    for c in &effective_batch.calendars {
        let id = match &c.proposed_calendar_id {
            Some(v) => v.clone(),
            None => CalendarId::new(deterministic_canonical_id_str("cal", &c.extraction_item_id))
                .expect("deterministic Calendar ID satisfies ScheduleId rules"),
        };
        id_map.calendars.insert(c.extraction_item_id.clone(), id);
    }
    for r in &effective_batch.resources {
        let id = match &r.proposed_resource_id {
            Some(v) => v.clone(),
            None => ResourceId::new(deterministic_canonical_id_str("res", &r.extraction_item_id))
                .expect("deterministic Resource ID satisfies ScheduleId rules"),
        };
        id_map.resources.insert(r.extraction_item_id.clone(), id);
    }
    for ca in &effective_batch.cost_accounts {
        let id = match &ca.proposed_cost_account_id {
            Some(v) => v.clone(),
            None => {
                CostAccountId::new(deterministic_canonical_id_str("ca", &ca.extraction_item_id))
                    .expect("deterministic CostAccount ID satisfies ScheduleId rules")
            }
        };
        id_map
            .cost_accounts
            .insert(ca.extraction_item_id.clone(), id);
    }
    for a in &effective_batch.activities {
        let id = match &a.proposed_activity_id {
            Some(v) => v.clone(),
            None => ActivityId::new(deterministic_canonical_id_str("act", &a.extraction_item_id))
                .expect("deterministic Activity ID satisfies ScheduleId rules"),
        };
        id_map.activities.insert(a.extraction_item_id.clone(), id);
    }
    for d in &effective_batch.dependencies {
        let id = match &d.proposed_dependency_id {
            Some(v) => v.clone(),
            None => DependencyId::new(deterministic_canonical_id_str("dep", &d.extraction_item_id))
                .expect("deterministic Dependency ID satisfies ScheduleId rules"),
        };
        id_map.dependencies.insert(d.extraction_item_id.clone(), id);
    }
    for asn in &effective_batch.resource_assignments {
        let id = match &asn.proposed_assignment_id {
            Some(v) => v.clone(),
            None => ResourceAssignmentId::new(deterministic_canonical_id_str(
                "asn",
                &asn.extraction_item_id,
            ))
            .expect("deterministic Assignment ID satisfies ScheduleId rules"),
        };
        id_map
            .resource_assignments
            .insert(asn.extraction_item_id.clone(), id);
    }
    for con in &effective_batch.constraints {
        let id = match &con.proposed_constraint_id {
            Some(v) => v.clone(),
            None => ConstraintId::new(deterministic_canonical_id_str(
                "con",
                &con.extraction_item_id,
            ))
            .expect("deterministic Constraint ID satisfies ScheduleId rules"),
        };
        id_map
            .constraints
            .insert(con.extraction_item_id.clone(), id);
    }

    let project = Project {
        project_id: config.project_id.clone(),
        project_code: req_val(
            &proj_draft.project_code,
            &mut diagnostics,
            "project.project_code",
        )
        .cloned()
        .unwrap_or_default(),
        name: req_val(&proj_draft.name, &mut diagnostics, "project.name")
            .cloned()
            .unwrap_or_default(),
        description: proj_draft
            .description
            .as_ref()
            .and_then(|f| f.value.clone()),
        project_start: proj_draft
            .project_start
            .as_ref()
            .and_then(|f| f.value.clone()),
        planned_project_finish: proj_draft
            .planned_project_finish
            .as_ref()
            .and_then(|f| f.value.clone()),
        data_date: proj_draft.data_date.as_ref().and_then(|f| f.value.clone()),
        default_calendar_id: proj_draft
            .default_calendar_item_id
            .as_ref()
            .and_then(|f| f.value.as_ref())
            .and_then(|item| id_map.calendars.get(item).cloned()),
        base_currency: req_val(
            &proj_draft.base_currency,
            &mut diagnostics,
            "project.base_currency",
        )
        .cloned()
        .unwrap_or_else(|| CurrencyCode::new("USD").expect("static ISO code")),
        time_zone: proj_draft.time_zone.as_ref().and_then(|f| f.value.clone()),
        schedule_mode: req_val(
            &proj_draft.schedule_mode,
            &mut diagnostics,
            "project.schedule_mode",
        )
        .copied()
        .unwrap_or(crate::project::ScheduleMode::RetainedLogic),
        adapter_extensions: proj_draft.adapter_extensions.clone(),
    };

    let mut wbs_elements = Vec::with_capacity(effective_batch.wbs_elements.len());
    for w in &effective_batch.wbs_elements {
        wbs_elements.push(WbsElement {
            wbs_id: id_map.wbs[&w.extraction_item_id].clone(),
            project_id: config.project_id.clone(),
            wbs_code: req_val(&w.wbs_code, &mut diagnostics, "wbs.wbs_code")
                .cloned()
                .unwrap_or_default(),
            name: req_val(&w.name, &mut diagnostics, "wbs.name")
                .cloned()
                .unwrap_or_default(),
            parent_wbs_id: w
                .parent_wbs_item_id
                .as_ref()
                .and_then(|f| f.value.as_ref())
                .and_then(|pid| id_map.wbs.get(pid).cloned()),
            display_order: *req_val(&w.display_order, &mut diagnostics, "wbs.display_order")
                .unwrap_or(&0),
            description: w.description.as_ref().and_then(|f| f.value.clone()),
            adapter_extensions: w.adapter_extensions.clone(),
        });
    }

    let mut calendars = Vec::with_capacity(effective_batch.calendars.len());
    for c in &effective_batch.calendars {
        let Some(cal_type) = req_val(&c.calendar_type, &mut diagnostics, "calendar.calendar_type")
        else {
            continue;
        };
        let Some(tz) = req_val(&c.time_zone, &mut diagnostics, "calendar.time_zone") else {
            continue;
        };
        let Some(ww) = req_val(
            &c.default_working_week,
            &mut diagnostics,
            "calendar.default_working_week",
        ) else {
            continue;
        };
        calendars.push(Calendar {
            calendar_id: id_map.calendars[&c.extraction_item_id].clone(),
            project_id: config.project_id.clone(),
            name: req_val(&c.name, &mut diagnostics, "calendar.name")
                .cloned()
                .unwrap_or_default(),
            calendar_type: *cal_type,
            time_zone: tz.clone(),
            default_working_week: ww.clone(),
            holidays: c.holidays.iter().filter_map(|h| h.value.clone()).collect(),
            exceptions: c
                .exceptions
                .iter()
                .filter_map(|e| e.value.clone())
                .collect(),
            adapter_extensions: c.adapter_extensions.clone(),
        });
    }

    let mut cost_accounts = Vec::with_capacity(effective_batch.cost_accounts.len());
    for ca in &effective_batch.cost_accounts {
        cost_accounts.push(CostAccount {
            cost_account_id: id_map.cost_accounts[&ca.extraction_item_id].clone(),
            project_id: config.project_id.clone(),
            account_code: req_val(
                &ca.account_code,
                &mut diagnostics,
                "cost_account.account_code",
            )
            .cloned()
            .unwrap_or_default(),
            name: req_val(&ca.name, &mut diagnostics, "cost_account.name")
                .cloned()
                .unwrap_or_default(),
            parent_cost_account_id: ca
                .parent_cost_account_item_id
                .as_ref()
                .and_then(|f| f.value.as_ref())
                .and_then(|pid| id_map.cost_accounts.get(pid).cloned()),
            description: ca.description.as_ref().and_then(|f| f.value.clone()),
            adapter_extensions: ca.adapter_extensions.clone(),
        });
    }

    let mut resources = Vec::with_capacity(effective_batch.resources.len());
    for r in &effective_batch.resources {
        let Some(rtype) = req_val(&r.resource_type, &mut diagnostics, "resource.resource_type")
        else {
            continue;
        };
        let Some(uom) = req_val(
            &r.unit_of_measure,
            &mut diagnostics,
            "resource.unit_of_measure",
        ) else {
            continue;
        };
        let default_cost = proposed_money_to_cost_amount(
            r.default_cost_per_unit.as_ref(),
            "Not specified in extracted source document",
        );
        let default_currency = r
            .default_cost_per_unit
            .as_ref()
            .and_then(|f| f.value.as_ref())
            .and_then(|m| m.currency.clone());
        resources.push(Resource {
            resource_id: id_map.resources[&r.extraction_item_id].clone(),
            project_id: config.project_id.clone(),
            resource_code: req_val(&r.resource_code, &mut diagnostics, "resource.resource_code")
                .cloned()
                .unwrap_or_default(),
            name: req_val(&r.name, &mut diagnostics, "resource.name")
                .cloned()
                .unwrap_or_default(),
            description: None,
            resource_type: *rtype,
            unit_of_measure: uom.clone(),
            default_calendar_id: r
                .calendar_item_id
                .as_ref()
                .and_then(|f| f.value.as_ref())
                .and_then(|cid| id_map.calendars.get(cid).cloned()),
            default_currency,
            unit_cost: default_cost,
            adapter_extensions: r.adapter_extensions.clone(),
        });
    }

    let mut activities = Vec::with_capacity(effective_batch.activities.len());
    for a in &effective_batch.activities {
        let Some(act_type) = req_val(&a.activity_type, &mut diagnostics, "activity.activity_type")
        else {
            continue;
        };
        let Some(dur_prop) = req_val(
            &a.original_duration,
            &mut diagnostics,
            "activity.original_duration",
        ) else {
            continue;
        };
        let orig_dur = match dur_prop.to_schedule_duration() {
            Ok(d) => d,
            Err(e) => {
                diagnostics.push(format!(
                    "Invalid original_duration on '{}': {e}",
                    a.extraction_item_id
                ));
                continue;
            }
        };
        let rem_dur = match a.remaining_duration.as_ref().and_then(|f| f.value.as_ref()) {
            Some(p) => match p.to_schedule_duration() {
                Ok(d) => Some(d),
                Err(e) => {
                    diagnostics.push(format!(
                        "Invalid remaining_duration on '{}': {e}",
                        a.extraction_item_id
                    ));
                    continue;
                }
            },
            None => None,
        };
        let act_dur = match a.actual_duration.as_ref().and_then(|f| f.value.as_ref()) {
            Some(p) => match p.to_schedule_duration() {
                Ok(d) => Some(d),
                Err(e) => {
                    diagnostics.push(format!(
                        "Invalid actual_duration on '{}': {e}",
                        a.extraction_item_id
                    ));
                    continue;
                }
            },
            None => None,
        };
        let status = *req_val(&a.status, &mut diagnostics, "activity.status")
            .unwrap_or(&ActivityStatus::NotStarted);

        let doc = primary_doc_for_item(
            &effective_batch,
            &[
                &a.activity_code.evidence,
                &a.name.evidence,
                &a.original_duration.evidence,
            ],
        );

        let mut prov_pairs: Vec<(&str, &Vec<EvidenceReference>)> = vec![
            ("activity_code", &a.activity_code.evidence),
            ("name", &a.name.evidence),
            ("activity_type", &a.activity_type.evidence),
            ("original_duration", &a.original_duration.evidence),
            ("status", &a.status.evidence),
        ];
        if let Some(f) = &a.remaining_duration {
            prov_pairs.push(("remaining_duration", &f.evidence));
        }
        if let Some(f) = &a.budgeted_cost {
            prov_pairs.push(("budgeted_cost", &f.evidence));
        }
        if let Some(f) = &a.actual_cost {
            prov_pairs.push(("actual_cost", &f.evidence));
        }
        if let Some(f) = &a.remaining_cost {
            prov_pairs.push(("remaining_cost", &f.evidence));
        }

        let external_notes: Vec<String> = a
            .external_cpm_notes
            .iter()
            .map(|n| {
                format!(
                    "untrusted_pdf_reference:{}: {}",
                    n.metric_name, n.reported_text
                )
            })
            .collect();

        let first_ev = a
            .activity_code
            .evidence
            .first()
            .or_else(|| a.original_duration.evidence.first());

        let source_provenance = Some(SourceProvenance {
            source_document: doc.map(|d| d.document_name.clone()),
            source_document_id: doc.map(|d| d.source_document_id.clone()),
            source_document_sha256: doc.map(|d| d.document_sha256.clone()),
            pdf_page: first_ev.and_then(|e| e.pdf_page),
            table_id: first_ev.and_then(|e| e.table_id.clone()),
            row_index: first_ev.and_then(|e| e.row_index),
            uncertainty_flags: Vec::new(),
            confidence_note: None,
            field_provenance: collect_field_provenance(prov_pairs),
            external_reference_notes: external_notes,
        });

        activities.push(Activity {
            activity_id: id_map.activities[&a.extraction_item_id].clone(),
            project_id: config.project_id.clone(),
            activity_code: req_val(&a.activity_code, &mut diagnostics, "activity.activity_code")
                .cloned()
                .unwrap_or_default(),
            name: req_val(&a.name, &mut diagnostics, "activity.name")
                .cloned()
                .unwrap_or_default(),
            description: a.description.as_ref().and_then(|f| f.value.clone()),
            wbs_id: a
                .wbs_item_id
                .as_ref()
                .and_then(|f| f.value.as_ref())
                .and_then(|wid| id_map.wbs.get(wid).cloned()),
            activity_type: *act_type,
            original_duration: orig_dur,
            remaining_duration: rem_dur,
            actual_duration: act_dur,
            planned_start: a.planned_start.as_ref().and_then(|f| f.value.clone()),
            planned_finish: a.planned_finish.as_ref().and_then(|f| f.value.clone()),
            actual_start: a.actual_start.as_ref().and_then(|f| f.value.clone()),
            actual_finish: a.actual_finish.as_ref().and_then(|f| f.value.clone()),
            percent_complete: a.percent_complete.as_ref().and_then(|f| f.value),
            percent_complete_type: a
                .percent_complete_type
                .as_ref()
                .and_then(|f| f.value)
                .unwrap_or(PercentCompleteType::Duration),
            calendar_id: a
                .calendar_item_id
                .as_ref()
                .and_then(|f| f.value.as_ref())
                .and_then(|cid| id_map.calendars.get(cid).cloned()),
            cost_account_id: a
                .cost_account_item_id
                .as_ref()
                .and_then(|f| f.value.as_ref())
                .and_then(|cid| id_map.cost_accounts.get(cid).cloned()),
            budgeted_cost: proposed_money_to_cost_amount(
                a.budgeted_cost.as_ref(),
                "Not specified in extracted source document",
            ),
            actual_cost: proposed_money_to_cost_amount(
                a.actual_cost.as_ref(),
                "Not specified in extracted source document",
            ),
            remaining_cost: proposed_money_to_cost_amount(
                a.remaining_cost.as_ref(),
                "Not specified in extracted source document",
            ),
            status,
            source_provenance,
            adapter_extensions: a.adapter_extensions.clone(),
        });
    }

    let mut dependencies = Vec::with_capacity(effective_batch.dependencies.len());
    for d in &effective_batch.dependencies {
        let Some(pred_item) = req_val(
            &d.predecessor_activity_item_id,
            &mut diagnostics,
            "dependency.predecessor_activity_item_id",
        ) else {
            continue;
        };
        let Some(succ_item) = req_val(
            &d.successor_activity_item_id,
            &mut diagnostics,
            "dependency.successor_activity_item_id",
        ) else {
            continue;
        };
        let Some(rel_type) = req_val(
            &d.relationship_type,
            &mut diagnostics,
            "dependency.relationship_type",
        ) else {
            continue;
        };
        let Some(lag_prop) = req_val(&d.lag, &mut diagnostics, "dependency.lag") else {
            continue;
        };
        let lag = match lag_prop.to_signed_duration() {
            Ok(l) => l,
            Err(e) => {
                diagnostics.push(format!(
                    "Invalid dependency lag on '{}': {e}",
                    d.extraction_item_id
                ));
                continue;
            }
        };
        let Some(raw_basis) = req_val(
            &d.lag_calendar_basis,
            &mut diagnostics,
            "dependency.lag_calendar_basis",
        ) else {
            continue;
        };
        let basis = match (&raw_basis, &d.lag_explicit_calendar_item_id) {
            (_, Some(field)) if field.value.is_some() => {
                let cal_item = field.value.as_ref().expect("checked");
                LagCalendarBasis::ExplicitCalendar(id_map.calendars[cal_item].clone())
            }
            _ => raw_basis.clone(),
        };
        dependencies.push(Dependency {
            dependency_id: id_map.dependencies[&d.extraction_item_id].clone(),
            project_id: config.project_id.clone(),
            predecessor_activity_id: id_map.activities[pred_item].clone(),
            successor_activity_id: id_map.activities[succ_item].clone(),
            relationship_type: *rel_type,
            lag,
            lag_calendar_basis: basis,
            adapter_extensions: d.adapter_extensions.clone(),
        });
    }

    let mut resource_assignments = Vec::with_capacity(effective_batch.resource_assignments.len());
    for asn in &effective_batch.resource_assignments {
        let Some(act_item) = req_val(
            &asn.activity_item_id,
            &mut diagnostics,
            "assignment.activity_item_id",
        ) else {
            continue;
        };
        let Some(res_item) = req_val(
            &asn.resource_item_id,
            &mut diagnostics,
            "assignment.resource_item_id",
        ) else {
            continue;
        };
        let Some(planned_qty) = req_val(
            &asn.planned_quantity,
            &mut diagnostics,
            "assignment.planned_quantity",
        ) else {
            continue;
        };
        let Some(uom) = req_val(
            &asn.unit_of_measure,
            &mut diagnostics,
            "assignment.unit_of_measure",
        ) else {
            continue;
        };
        resource_assignments.push(ResourceAssignment {
            resource_assignment_id: id_map.resource_assignments[&asn.extraction_item_id].clone(),
            project_id: config.project_id.clone(),
            activity_id: id_map.activities[act_item].clone(),
            resource_id: id_map.resources[res_item].clone(),
            cost_account_id: asn
                .cost_account_item_id
                .as_ref()
                .and_then(|f| f.value.as_ref())
                .and_then(|cid| id_map.cost_accounts.get(cid).cloned()),
            planned_quantity: Some(*planned_qty),
            unit_of_measure: uom.clone(),
            actual_quantity: asn.actual_quantity.as_ref().and_then(|f| f.value),
            remaining_quantity: asn.remaining_quantity.as_ref().and_then(|f| f.value),
            planned_cost: proposed_money_to_cost_amount(
                asn.planned_cost.as_ref(),
                "Not specified in extracted source document",
            ),
            actual_cost: proposed_money_to_cost_amount(
                asn.actual_cost.as_ref(),
                "Not specified in extracted source document",
            ),
            remaining_cost: proposed_money_to_cost_amount(
                asn.remaining_cost.as_ref(),
                "Not specified in extracted source document",
            ),
            adapter_extensions: asn.adapter_extensions.clone(),
        });
    }

    let mut constraints = Vec::with_capacity(effective_batch.constraints.len());
    for c in &effective_batch.constraints {
        let Some(raw_scope) = req_val(&c.scope, &mut diagnostics, "constraint.scope") else {
            continue;
        };
        let Some(ctype) = req_val(
            &c.constraint_type,
            &mut diagnostics,
            "constraint.constraint_type",
        ) else {
            continue;
        };
        let Some(strength) = req_val(&c.strength, &mut diagnostics, "constraint.strength") else {
            continue;
        };
        let scope = match raw_scope {
            ExtractedConstraintScope::Activity => {
                let Some(aid) = c
                    .activity_item_id
                    .as_ref()
                    .and_then(|f| f.value.as_ref())
                    .and_then(|item| id_map.activities.get(item).cloned())
                else {
                    diagnostics.push(format!(
                        "Activity constraint '{}' is missing resolved activity_item_id",
                        c.extraction_item_id
                    ));
                    continue;
                };
                ConstraintScope::Activity(aid)
            }
            ExtractedConstraintScope::Project => {
                ConstraintScope::Project(config.project_id.clone())
            }
        };
        constraints.push(ScheduleConstraint {
            constraint_id: id_map.constraints[&c.extraction_item_id].clone(),
            project_id: config.project_id.clone(),
            scope,
            constraint_type: *ctype,
            strength: *strength,
            constraint_date: c.constraint_date.as_ref().and_then(|f| f.value.clone()),
            description: c.rationale.as_ref().and_then(|f| f.value.clone()),
            source: Some(format!("extraction:{}", effective_batch.extractor_name)),
            metadata: BTreeMap::new(),
        });
    }

    if !diagnostics.is_empty() {
        return MaterializationReport {
            status: MaterializationStatus::BlockedUnresolvedExtraction,
            model: None,
            id_map,
            extraction_validation,
            model_validation: None,
            review_application,
            diagnostics,
        };
    }

    let source_artifacts: Vec<ArtifactProvenanceRef> = effective_batch
        .source_documents
        .iter()
        .map(|d| ArtifactProvenanceRef {
            artifact_id: d.source_document_id.to_string(),
            path: d.document_name.clone(),
            sha256: d.document_sha256.clone(),
            artifact_type: Some(d.media_type.clone()),
            description: d
                .source_system
                .as_ref()
                .map(|s| format!("Extracted via {} ({s})", effective_batch.extractor_name))
                .or_else(|| Some(format!("Extracted via {}", effective_batch.extractor_name))),
        })
        .collect();

    let mut model = ScheduleModel {
        schema_version: SCHEDULE_MODEL_SCHEMA_VERSION.to_string(),
        project,
        wbs: wbs_elements,
        activities,
        dependencies,
        calendars,
        resources,
        resource_assignments,
        cost_accounts,
        exchange_rates: proj_draft
            .exchange_rates
            .iter()
            .filter_map(|r| r.value.clone())
            .collect(),
        constraints,
        // Critical safety rule: extraction NEVER populates calculation results.
        calculation_results: None,
        revision: CempRevisionBinding {
            cemp_project_id: config.model_version.clone(),
            cemp_project_revision: None,
            schedule_revision: config.revision_number,
            model_sha256: None,
            source_artifacts,
            export_artifacts: Vec::new(),
        },
        authority_status: ScheduleAuthorityStatus::Draft,
        adapter_extensions: BTreeMap::new(),
    };

    let model_validation = model.validate();
    if let Err(err) = model.validate_strict() {
        diagnostics.push(format!("Canonical schedule validation failed: {err}"));
        model.authority_status = ScheduleAuthorityStatus::Draft;
        if let Ok(sha) = model.canonical_sha256() {
            model.revision.model_sha256 = Some(sha);
        }
        return MaterializationReport {
            status: MaterializationStatus::BlockedInvalidScheduleModel,
            model: Some(model),
            id_map,
            extraction_validation,
            model_validation: Some(model_validation),
            review_application,
            diagnostics,
        };
    }

    // Determine whether the supplied review authorizes HumanReviewed authority directly.
    let mut granted_human_reviewed = false;
    if let Some(rev) = review {
        if rev.decision.grants_approval()
            && !rev
                .field_decisions
                .iter()
                .any(|d| matches!(d.action, FieldReviewAction::RejectField))
        {
            let mut candidate = model.clone();
            candidate.authority_status = ScheduleAuthorityStatus::HumanReviewed;
            if let Ok(human_sha) = candidate.canonical_sha256() {
                if rev.bound_reviewed_model_sha256 == human_sha {
                    granted_human_reviewed = true;
                }
            }
        }
    }

    model.authority_status = if granted_human_reviewed {
        ScheduleAuthorityStatus::HumanReviewed
    } else {
        ScheduleAuthorityStatus::ModelSchemaValidated
    };
    if let Ok(sha) = model.canonical_sha256() {
        model.revision.model_sha256 = Some(sha);
    }

    MaterializationReport {
        status: MaterializationStatus::MaterializedValid,
        model: Some(model),
        id_map,
        extraction_validation,
        model_validation: Some(model_validation),
        review_application,
        diagnostics,
    }
}

/// Evaluates whether `model` is strictly eligible for downstream export (e.g. M7.5–M7.6).
///
/// Enforces:
/// 1. No unresolved extraction uncertainties when an [`ExtractionBatch`] is supplied.
/// 2. Cryptographic source-document SHA-256 consistency across document descriptors,
///    model activity/revision provenance, and the review binding.
/// 3. Full canonical [`ScheduleModel::validate_strict`] correctness.
/// 4. Explicit approving [`HumanReviewRecord`] bound to the exact reviewed model SHA-256,
///    project ID, and schedule revision number.
pub fn check_schedule_export_eligibility(
    model: &ScheduleModel,
    batch: Option<&ExtractionBatch>,
    review: Option<&HumanReviewRecord>,
    limits: &ExtractionLimits,
) -> ExportEligibilityReport {
    let mut reasons = Vec::new();
    let computed_model_sha = model.canonical_sha256().ok();
    let computed_review_sha = review.and_then(|r| r.canonical_sha256().ok());

    if let Some(b) = batch {
        if let Err(ExtractionError::LimitExceeded {
            collection,
            count,
            max,
        }) = b.check_collection_limits(limits)
        {
            reasons.push(format!(
                "Extraction collection '{collection}' length {count} exceeds limit {max}"
            ));
            return ExportEligibilityReport {
                status: ExportEligibilityStatus::BlockedUnresolvedExtraction,
                is_eligible: false,
                model_sha256: computed_model_sha,
                review_sha256: computed_review_sha,
                blocking_reasons: reasons,
            };
        }
        let report = validate_extraction_batch(b, limits);
        if !report.is_valid() || report.unresolved_field_count > 0 {
            reasons.push(format!(
                "Extraction batch has {} blocking issue(s) and {} unresolved field(s)",
                report.blocking_count, report.unresolved_field_count
            ));
            return ExportEligibilityReport {
                status: ExportEligibilityStatus::BlockedUnresolvedExtraction,
                is_eligible: false,
                model_sha256: computed_model_sha,
                review_sha256: computed_review_sha,
                blocking_reasons: reasons,
            };
        }
    }

    // Provenance consistency checks across batch, model, and review.
    if let Err(provenance_msg) = check_provenance_consistency(model, batch, review) {
        reasons.push(provenance_msg);
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedProvenanceMismatch,
            is_eligible: false,
            model_sha256: computed_model_sha,
            review_sha256: computed_review_sha,
            blocking_reasons: reasons,
        };
    }

    if let Err(err) = model.validate_strict() {
        reasons.push(format!(
            "Canonical schedule model failed strict validation: {err}"
        ));
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedInvalidScheduleModel,
            is_eligible: false,
            model_sha256: computed_model_sha,
            review_sha256: computed_review_sha,
            blocking_reasons: reasons,
        };
    }

    let Some(rev) = review else {
        reasons.push("Missing required HumanReviewRecord authorizing this revision".to_string());
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedMissingReview,
            is_eligible: false,
            model_sha256: computed_model_sha,
            review_sha256: None,
            blocking_reasons: reasons,
        };
    };

    if let Some(b) = batch {
        if let Err(err) = validate_human_review_record(rev, b, limits) {
            let status = match err {
                HumanReviewError::BatchMismatch(_) => ExportEligibilityStatus::BlockedStaleApproval,
                HumanReviewError::Provenance(_) => {
                    ExportEligibilityStatus::BlockedProvenanceMismatch
                }
                _ => ExportEligibilityStatus::BlockedMissingReview,
            };
            reasons.push(format!("Human review validation failed: {err}"));
            return ExportEligibilityReport {
                status,
                is_eligible: false,
                model_sha256: computed_model_sha,
                review_sha256: computed_review_sha,
                blocking_reasons: reasons,
            };
        }
    } else if rev.decision.requires_rationale()
        && rev
            .decision_rationale
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
    {
        reasons.push("Human review decision requires non-empty decision_rationale".to_string());
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedMissingReview,
            is_eligible: false,
            model_sha256: computed_model_sha,
            review_sha256: computed_review_sha,
            blocking_reasons: reasons,
        };
    } else if let Err(err) = validate_sha256_hex(&rev.bound_reviewed_model_sha256)
        .and_then(|_| validate_sha256_hex(&rev.bound_extraction_batch_sha256))
    {
        reasons.push(format!("Human review has malformed SHA-256 digest: {err}"));
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedMissingReview,
            is_eligible: false,
            model_sha256: computed_model_sha,
            review_sha256: computed_review_sha,
            blocking_reasons: reasons,
        };
    }

    if !rev.decision.grants_approval() {
        reasons.push(format!(
            "Human review decision {:?} does not authorize export",
            rev.decision
        ));
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedMissingReview,
            is_eligible: false,
            model_sha256: computed_model_sha,
            review_sha256: computed_review_sha,
            blocking_reasons: reasons,
        };
    }

    if rev
        .field_decisions
        .iter()
        .any(|d| matches!(d.action, FieldReviewAction::RejectField))
    {
        reasons.push("Human review contains rejected field decisions".to_string());
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedMissingReview,
            is_eligible: false,
            model_sha256: computed_model_sha,
            review_sha256: computed_review_sha,
            blocking_reasons: reasons,
        };
    }

    let Some(actual_model_sha) = &computed_model_sha else {
        reasons.push("Unable to compute canonical SHA-256 for ScheduleModel".to_string());
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedInvalidScheduleModel,
            is_eligible: false,
            model_sha256: None,
            review_sha256: computed_review_sha,
            blocking_reasons: reasons,
        };
    };

    if rev.bound_project_id != model.project.project_id {
        reasons.push(format!(
            "Review binds project '{}', model holds project '{}'",
            rev.bound_project_id, model.project.project_id
        ));
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedStaleApproval,
            is_eligible: false,
            model_sha256: computed_model_sha,
            review_sha256: computed_review_sha,
            blocking_reasons: reasons,
        };
    }

    if rev.bound_schedule_revision != model.revision.schedule_revision {
        reasons.push(format!(
            "Review binds schedule revision {}, model is at revision {}",
            rev.bound_schedule_revision, model.revision.schedule_revision
        ));
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedStaleApproval,
            is_eligible: false,
            model_sha256: computed_model_sha,
            review_sha256: computed_review_sha,
            blocking_reasons: reasons,
        };
    }

    if let Some(declared_model_sha) = &model.revision.model_sha256 {
        if declared_model_sha != actual_model_sha {
            reasons.push(format!(
                "Model revision.model_sha256 '{declared_model_sha}' is stale compared to canonical SHA '{actual_model_sha}'"
            ));
            return ExportEligibilityReport {
                status: ExportEligibilityStatus::BlockedStaleApproval,
                is_eligible: false,
                model_sha256: computed_model_sha,
                review_sha256: computed_review_sha,
                blocking_reasons: reasons,
            };
        }
    }

    if &rev.bound_reviewed_model_sha256 != actual_model_sha {
        reasons.push(format!(
            "Review approval hash '{}' does not match current canonical ScheduleModel SHA '{}'",
            rev.bound_reviewed_model_sha256, actual_model_sha
        ));
        return ExportEligibilityReport {
            status: ExportEligibilityStatus::BlockedStaleApproval,
            is_eligible: false,
            model_sha256: computed_model_sha,
            review_sha256: computed_review_sha,
            blocking_reasons: reasons,
        };
    }

    ExportEligibilityReport {
        status: ExportEligibilityStatus::EligibleForExport,
        is_eligible: true,
        model_sha256: computed_model_sha,
        review_sha256: computed_review_sha,
        blocking_reasons: Vec::new(),
    }
}

fn check_provenance_consistency(
    model: &ScheduleModel,
    batch: Option<&ExtractionBatch>,
    review: Option<&HumanReviewRecord>,
) -> Result<(), String> {
    let batch_docs: Option<BTreeMap<SourceDocumentId, String>> = batch.map(|b| {
        b.source_documents
            .iter()
            .map(|d| (d.source_document_id.clone(), d.document_sha256.clone()))
            .collect()
    });

    if let (Some(b_docs), Some(rev)) = (&batch_docs, review) {
        if &rev.bound_source_document_hashes != b_docs {
            return Err(
                "Source document SHA-256 hashes differ between extraction batch and human review"
                    .to_string(),
            );
        }
    }

    let authoritative_docs: Option<&BTreeMap<SourceDocumentId, String>> = review
        .map(|r| &r.bound_source_document_hashes)
        .or(batch_docs.as_ref());

    if let Some(auth_docs) = authoritative_docs {
        for art in &model.revision.source_artifacts {
            if let Ok(doc_id) = SourceDocumentId::new(art.artifact_id.clone()) {
                if let Some(expected_sha) = auth_docs.get(&doc_id) {
                    if art.sha256 != *expected_sha {
                        return Err(format!(
                            "Model revision source_artifact '{}' SHA '{}' mismatches bound source SHA '{}'",
                            art.artifact_id, art.sha256, expected_sha
                        ));
                    }
                }
            }
        }

        let mut referenced_doc_ids = BTreeSet::new();
        for act in &model.activities {
            let Some(prov) = &act.source_provenance else {
                continue;
            };
            if let Some(doc_id) = &prov.source_document_id {
                referenced_doc_ids.insert(doc_id.clone());
                let Some(expected_sha) = auth_docs.get(doc_id) else {
                    return Err(format!(
                        "Activity '{}' references unregistered source document '{}'",
                        act.activity_code, doc_id
                    ));
                };
                if prov.source_document_sha256.as_deref() != Some(expected_sha.as_str()) {
                    return Err(format!(
                        "Activity '{}' provenance document SHA '{:?}' mismatches bound SHA '{}'",
                        act.activity_code, prov.source_document_sha256, expected_sha
                    ));
                }
            }
            for (field_name, ev_list) in &prov.field_provenance {
                for ev in ev_list {
                    referenced_doc_ids.insert(ev.source_document_id.clone());
                    let Some(expected_sha) = auth_docs.get(&ev.source_document_id) else {
                        return Err(format!(
                            "Activity '{}' field '{}' evidence references unknown source document '{}'",
                            act.activity_code, field_name, ev.source_document_id
                        ));
                    };
                    if &ev.source_document_sha256 != expected_sha {
                        return Err(format!(
                            "Activity '{}' field '{}' evidence SHA '{}' mismatches bound SHA '{}'",
                            act.activity_code, field_name, ev.source_document_sha256, expected_sha
                        ));
                    }
                }
            }
        }
        if auth_docs.is_empty() && !referenced_doc_ids.is_empty() {
            return Err(
                "Model references source documents absent from bound review/batch".to_string(),
            );
        }
    }

    Ok(())
}
