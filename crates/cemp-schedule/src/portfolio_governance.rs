//! P6-H11 Multi-Project Portfolio, EPS/OBS Governance Registers,
//! Headless Schedule Reporting, Document Reference Safety, and Scoped Timesheet Reconciliation.

use crate::cost::{CostError, CurrencyCode, ExactDecimal};
use crate::dependency::RelationshipType;
use crate::ids::{ActivityId, ProjectId, ResourceId, WbsId};
use crate::schema::ScheduleModel;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Canonical format tag for CEMP-native headless schedule/portfolio outputs.
pub const HEADLESS_REPORT_FORMAT_NATIVE_JSON: &str = "cemp-native-json.v1";

/// Enterprise Project Structure (EPS) node grouping related projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EpsNode {
    pub eps_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_eps_id: Option<String>,
    pub name: String,
}

/// Organizational Breakdown Structure (OBS) responsibility node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ObsNode {
    pub obs_id: String,
    pub manager_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_obs_id: Option<String>,
}

/// Access & coverage boundary for a project referenced in a portfolio graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum PortfolioProjectScope {
    Accessible,
    ClosedOrInaccessible {
        external_reference: String,
        coverage_note: String,
    },
}

/// Scoped activity snapshot keyed strictly by `(project_id, activity_id)` to prevent
/// collisions when different projects share identical visible activity codes (e.g., `A100`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PortfolioActivitySummary {
    pub project_id: ProjectId,
    pub activity_id: ActivityId,
    pub activity_code: String,
    pub name: String,
    pub total_float_hours: i64,
    pub cost_variance_amount: ExactDecimal,
    pub currency: CurrencyCode,
    pub is_milestone: bool,
}

/// Explicit cross-project precedence link preserving target scope & access status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrossProjectLink {
    pub link_id: String,
    pub from_project_id: ProjectId,
    pub from_activity_id: ActivityId,
    pub to_project_id: ProjectId,
    pub to_activity_id: ActivityId,
    pub relationship_type: RelationshipType,
    pub lag_hours: i64,
}

/// Project node registered in [`PortfolioReadModel`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PortfolioProjectEntry {
    pub project_id: ProjectId,
    pub project_code: String,
    pub eps_id: String,
    pub obs_id: String,
    pub scope: PortfolioProjectScope,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activities: Vec<PortfolioActivitySummary>,
    #[serde(default)]
    pub shared_resource_demands: BTreeMap<ResourceId, ExactDecimal>,
}

/// Evaluated cross-project link annotated with target project accessibility coverage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ResolvedCrossProjectLink {
    pub link: CrossProjectLink,
    pub target_accessible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage_note: Option<String>,
}

/// Complete multi-project portfolio read model with OBS ownership, shared resource demand,
/// cross-project link coverage, and collision-free `(ProjectId, ActivityId)` indexing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PortfolioReadModel {
    pub eps_hierarchy: Vec<EpsNode>,
    pub obs_hierarchy: Vec<ObsNode>,
    pub accessible_project_ids: Vec<ProjectId>,
    pub closed_or_inaccessible_projects: Vec<(ProjectId, String, String)>,
    pub projects_by_obs: BTreeMap<String, Vec<ProjectId>>,
    pub scoped_activities: BTreeMap<(ProjectId, ActivityId), PortfolioActivitySummary>,
    pub shared_resource_demand_totals: BTreeMap<ResourceId, ExactDecimal>,
    pub cross_project_links: Vec<ResolvedCrossProjectLink>,
}

/// Builds a deterministic multi-project [`PortfolioReadModel`] from project entries and external links.
pub fn build_portfolio_read_model(
    eps_hierarchy: Vec<EpsNode>,
    obs_hierarchy: Vec<ObsNode>,
    projects: Vec<PortfolioProjectEntry>,
    links: Vec<CrossProjectLink>,
) -> Result<PortfolioReadModel, PortfolioGovernanceError> {
    let obs_ids: BTreeSet<&str> = obs_hierarchy.iter().map(|o| o.obs_id.as_str()).collect();
    let mut accessible_project_ids = Vec::new();
    let mut closed_or_inaccessible_projects = Vec::new();
    let mut projects_by_obs: BTreeMap<String, Vec<ProjectId>> = BTreeMap::new();
    let mut scoped_activities: BTreeMap<(ProjectId, ActivityId), PortfolioActivitySummary> =
        BTreeMap::new();
    let mut shared_resource_demand_totals: BTreeMap<ResourceId, ExactDecimal> = BTreeMap::new();
    let mut project_scope_map: BTreeMap<ProjectId, PortfolioProjectScope> = BTreeMap::new();

    for proj in projects {
        if !obs_ids.contains(proj.obs_id.as_str()) {
            return Err(PortfolioGovernanceError::UnknownObsReference {
                project_id: proj.project_id.to_string(),
                obs_id: proj.obs_id,
            });
        }
        projects_by_obs
            .entry(proj.obs_id.clone())
            .or_default()
            .push(proj.project_id.clone());
        project_scope_map.insert(proj.project_id.clone(), proj.scope.clone());

        match &proj.scope {
            PortfolioProjectScope::Accessible => {
                accessible_project_ids.push(proj.project_id.clone());
                for act in proj.activities {
                    let key = (proj.project_id.clone(), act.activity_id.clone());
                    if scoped_activities.insert(key, act).is_some() {
                        return Err(PortfolioGovernanceError::DuplicateScopedActivity {
                            project_id: proj.project_id.to_string(),
                        });
                    }
                }
                for (res_id, qty) in proj.shared_resource_demands {
                    let cur = shared_resource_demand_totals
                        .entry(res_id)
                        .or_insert(ExactDecimal::ZERO);
                    *cur = cur.checked_add(qty)?;
                }
            }
            PortfolioProjectScope::ClosedOrInaccessible {
                external_reference,
                coverage_note,
            } => {
                closed_or_inaccessible_projects.push((
                    proj.project_id.clone(),
                    external_reference.clone(),
                    coverage_note.clone(),
                ));
            }
        }
    }

    let mut cross_project_links = Vec::with_capacity(links.len());
    for link in links {
        let (target_accessible, external_reference, coverage_note) =
            match project_scope_map.get(&link.to_project_id) {
                Some(PortfolioProjectScope::Accessible) => (true, None, None),
                Some(PortfolioProjectScope::ClosedOrInaccessible {
                    external_reference,
                    coverage_note,
                }) => (
                    false,
                    Some(external_reference.clone()),
                    Some(coverage_note.clone()),
                ),
                None => (
                    false,
                    Some(format!("EXTERNAL_UNCATALOGUED:{}", link.to_project_id)),
                    Some("Target project not present in current access scope".to_string()),
                ),
            };
        cross_project_links.push(ResolvedCrossProjectLink {
            link,
            target_accessible,
            external_reference,
            coverage_note,
        });
    }

    Ok(PortfolioReadModel {
        eps_hierarchy,
        obs_hierarchy,
        accessible_project_ids,
        closed_or_inaccessible_projects,
        projects_by_obs,
        scoped_activities,
        shared_resource_demand_totals,
        cross_project_links,
    })
}

/// Governance threshold criterion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum ThresholdRuleKind {
    TotalFloatBelowHours { min_hours: i64 },
    CostOverrunGreaterThan { max_overrun: ExactDecimal },
}

/// Typed schedule/cost alert threshold bound to responsible OBS party.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThresholdDefinition {
    pub threshold_id: String,
    pub project_id: ProjectId,
    pub responsible_party: String,
    pub rule: ThresholdRuleKind,
    pub source_revision: u64,
}

/// Lifecycle state of an auditable governance issue.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum IssueStatus {
    Open,
    Triggered,
    Mitigated,
    Closed,
}

/// Tracked governance issue emitted when a threshold triggers (with provenance & disposition).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct IssueRegisterEntry {
    pub issue_id: String,
    pub project_id: ProjectId,
    pub activity_id: ActivityId,
    pub triggered_rule_id: String,
    pub responsible_party: String,
    pub status: IssueStatus,
    pub source_revision: u64,
    pub detail: String,
    pub disposition: String,
}

/// Evaluates [`ThresholdDefinition`] rules deterministically over [`PortfolioReadModel`].
pub fn evaluate_portfolio_thresholds(
    portfolio: &PortfolioReadModel,
    thresholds: &[ThresholdDefinition],
) -> Vec<IssueRegisterEntry> {
    let mut issues = Vec::new();
    for th in thresholds {
        for ((proj_id, act_id), act) in &portfolio.scoped_activities {
            if proj_id != &th.project_id {
                continue;
            }
            let detail_opt = match &th.rule {
                ThresholdRuleKind::TotalFloatBelowHours { min_hours } => {
                    (act.total_float_hours < *min_hours).then(|| {
                        format!(
                            "Activity '{}:{}' total_float_hours ({}) < threshold ({})",
                            proj_id, act_id, act.total_float_hours, min_hours
                        )
                    })
                }
                ThresholdRuleKind::CostOverrunGreaterThan { max_overrun } => {
                    // Cost variance < 0 implies overrun; compare `-cv > max_overrun`
                    let neg_cv = act.cost_variance_amount.checked_neg().ok();
                    neg_cv.and_then(|overrun| {
                        (overrun > *max_overrun).then(|| {
                            format!(
                                "Activity '{}:{}' overrun ({} {}) > threshold ({})",
                                proj_id, act_id, overrun, act.currency, max_overrun
                            )
                        })
                    })
                }
            };
            if let Some(detail) = detail_opt {
                issues.push(IssueRegisterEntry {
                    issue_id: format!("ISS-{}-{}", th.threshold_id, act_id),
                    project_id: proj_id.clone(),
                    activity_id: act_id.clone(),
                    triggered_rule_id: th.threshold_id.clone(),
                    responsible_party: th.responsible_party.clone(),
                    status: IssueStatus::Triggered,
                    source_revision: th.source_revision,
                    detail,
                    disposition: "Pending OBS owner review".to_string(),
                });
            }
        }
    }
    issues
}

/// Typed schedule/cost risk register entry linked cleanly to target activity and revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RiskRegisterEntry {
    pub risk_id: String,
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_activity_id: Option<ActivityId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_id: Option<WbsId>,
    pub probability_bps: u16,
    pub cost_impact_estimate: ExactDecimal,
    pub currency: CurrencyCode,
    pub response_status: String,
    pub owner: String,
    pub source_revision: u64,
}

/// Metadata reference to an external project work product/document without auto-dereferencing paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkProductDocumentRef {
    pub document_id: String,
    pub project_id: ProjectId,
    pub relative_path: String,
    pub revision: u64,
    pub sha256: String,
    pub required_role: String,
}

/// Validates a [`WorkProductDocumentRef`] against path traversal, drive/UNC prefixes,
/// and untrusted characters without performing implicit filesystem reads.
pub fn validate_work_product_document_ref(
    doc: &WorkProductDocumentRef,
    caller_role: &str,
) -> Result<(), PortfolioGovernanceError> {
    let p = doc.relative_path.trim();
    if p.is_empty()
        || p.contains('\0')
        || p.starts_with('/')
        || p.starts_with('\\')
        || p.contains("..")
        || p.chars().nth(1) == Some(':')
    {
        return Err(PortfolioGovernanceError::UnsafeDocumentReference {
            document_id: doc.document_id.clone(),
            reason: format!(
                "Path '{}' failed containment hygiene checks",
                doc.relative_path
            ),
        });
    }
    if caller_role != doc.required_role && caller_role != "portfolio_admin" {
        return Err(PortfolioGovernanceError::DocumentAccessDenied {
            document_id: doc.document_id.clone(),
            required_role: doc.required_role.clone(),
            caller_role: caller_role.to_string(),
        });
    }
    Ok(())
}

/// Supported headless schedule/portfolio visual/tabular view kinds.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HeadlessReportKind {
    TimescaledGantt,
    GroupedActivityTable,
    CriticalDrivingPath,
    LogicDiagram,
    ResourceHistogram,
    UsageSpread,
    PeriodCosts,
    BaselineVariance,
    MilestoneDashboard,
}

/// Explicit reproducible selection criteria driving headless schedule reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HeadlessReportSelection {
    pub report_kind: HeadlessReportKind,
    pub data_date_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<String>,
    pub date_axis_policy: String,
    pub currency: CurrencyCode,
}

/// Generated headless CEMP-native report artifact bound by selection & output SHA-256 digests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HeadlessReportArtifact {
    pub report_kind: HeadlessReportKind,
    pub output_format_label: String,
    pub native_p6_layout_preserved: bool,
    pub selection: HeadlessReportSelection,
    pub selection_sha256: String,
    pub output_sha256: String,
    pub row_count: usize,
    pub rows_json: serde_json::Value,
}

/// Generates a byte-for-byte reproducible CEMP-native headless schedule report from a [`ScheduleModel`]
/// and saved [`HeadlessReportSelection`].
pub fn generate_headless_schedule_report(
    model: &ScheduleModel,
    selection: &HeadlessReportSelection,
) -> Result<HeadlessReportArtifact, PortfolioGovernanceError> {
    let mut rows: Vec<serde_json::Value> = Vec::new();
    let mut acts: Vec<_> = model.activities.iter().collect();
    acts.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));

    for act in acts {
        let cpm = model
            .calculation_results
            .as_ref()
            .and_then(|r| r.activity_results.get(&act.activity_id));
        match selection.report_kind {
            HeadlessReportKind::CriticalDrivingPath if cpm.is_none_or(|c| !c.is_critical) => {
                continue;
            }
            HeadlessReportKind::MilestoneDashboard if !act.activity_type.is_milestone() => {
                continue;
            }
            _ => {}
        }
        rows.push(serde_json::json!({
            "activity_id": act.activity_id.to_string(),
            "activity_code": act.activity_code,
            "name": act.name,
            "wbs_id": act.wbs_id.as_ref().map(ToString::to_string),
            "status": format!("{:?}", act.status),
            "early_start_ticks": cpm.map(|c| c.early_start.ticks()),
            "early_finish_ticks": cpm.map(|c| c.early_finish.ticks()),
            "total_float_ticks": cpm.map(|c| c.total_float.ticks()),
            "is_critical": cpm.map(|c| c.is_critical),
        }));
    }

    let sel_bytes = serde_json::to_vec(selection)
        .map_err(|e| PortfolioGovernanceError::Serialization(e.to_string()))?;
    let selection_sha256 = hex::encode(Sha256::digest(&sel_bytes));
    let payload = serde_json::json!({
        "format": HEADLESS_REPORT_FORMAT_NATIVE_JSON,
        "project_id": model.project.project_id.to_string(),
        "selection": selection,
        "rows": rows,
    });
    let out_bytes = serde_json::to_vec(&payload)
        .map_err(|e| PortfolioGovernanceError::Serialization(e.to_string()))?;
    let output_sha256 = hex::encode(Sha256::digest(&out_bytes));
    let row_count = payload["rows"].as_array().map_or(0, Vec::len);

    Ok(HeadlessReportArtifact {
        report_kind: selection.report_kind,
        output_format_label: HEADLESS_REPORT_FORMAT_NATIVE_JSON.to_string(),
        native_p6_layout_preserved: false,
        selection: selection.clone(),
        selection_sha256,
        output_sha256,
        row_count,
        rows_json: payload,
    })
}

/// Approval state for EPPM / Team Member pending progress timesheet intake.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TimesheetApprovalStatus {
    PendingHumanApproval,
    ApprovedByOwner,
    RejectedByOwner,
}

/// Scoped Team Member timesheet submission preserving approval ownership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PendingTimesheetEntry {
    pub timesheet_id: String,
    pub project_id: ProjectId,
    pub activity_id: ActivityId,
    pub resource_id: ResourceId,
    pub reported_hours: ExactDecimal,
    pub submitter: String,
    pub approval_owner: String,
    pub approval_status: TimesheetApprovalStatus,
}

/// Reconciliation outcome separating approved intake, unapproved holds, and host-only actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TimesheetReconciliationReport {
    pub approved_entries: Vec<PendingTimesheetEntry>,
    pub held_pending_or_rejected_entries: Vec<PendingTimesheetEntry>,
    pub connected_actions_covered: Vec<String>,
    pub operator_host_only_actions: Vec<String>,
}

/// Reconciles pending timesheets inside `allowed_project_ids`, preserving human approval ownership
/// and refusing to promote unapproved/pending submissions into posted actuals.
pub fn reconcile_pending_timesheets(
    entries: &[PendingTimesheetEntry],
    allowed_project_ids: &BTreeSet<ProjectId>,
) -> Result<TimesheetReconciliationReport, PortfolioGovernanceError> {
    let mut approved_entries = Vec::new();
    let mut held_pending_or_rejected_entries = Vec::new();

    for e in entries {
        if !allowed_project_ids.contains(&e.project_id) {
            return Err(PortfolioGovernanceError::TimesheetScopeDenied {
                timesheet_id: e.timesheet_id.clone(),
                project_id: e.project_id.to_string(),
            });
        }
        if e.reported_hours.is_negative() {
            return Err(PortfolioGovernanceError::Cost(CostError::NegativeCost(
                e.reported_hours.to_string(),
            )));
        }
        match e.approval_status {
            TimesheetApprovalStatus::ApprovedByOwner => approved_entries.push(e.clone()),
            TimesheetApprovalStatus::PendingHumanApproval
            | TimesheetApprovalStatus::RejectedByOwner => {
                held_pending_or_rejected_entries.push(e.clone())
            }
        }
    }

    Ok(TimesheetReconciliationReport {
        approved_entries,
        held_pending_or_rejected_entries,
        connected_actions_covered: vec![
            "Read-only Team Member pending hours query (mock/contract only offline)".to_string(),
            "Human-approved reconciliation preview".to_string(),
        ],
        operator_host_only_actions: vec![
            "Native EPPM Apply Actuals / Approve Timesheets commit in live deployment".to_string(),
            "Enterprise role & user administration".to_string(),
        ],
    })
}

/// Errors emitted by P6-H11 portfolio, governance, document safety, and timesheet reconciliation.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum PortfolioGovernanceError {
    #[error(transparent)]
    Cost(#[from] CostError),
    #[error("Project '{project_id}' references unknown OBS node '{obs_id}'")]
    UnknownObsReference { project_id: String, obs_id: String },
    #[error("Duplicate activity_id inside project '{project_id}'")]
    DuplicateScopedActivity { project_id: String },
    #[error("Unsafe document reference '{document_id}': {reason}")]
    UnsafeDocumentReference { document_id: String, reason: String },
    #[error("Document '{document_id}' access denied for caller role '{caller_role}' (requires '{required_role}')")]
    DocumentAccessDenied {
        document_id: String,
        required_role: String,
        caller_role: String,
    },
    #[error("Timesheet '{timesheet_id}' targets project '{project_id}' outside allowed scope")]
    TimesheetScopeDenied {
        timesheet_id: String,
        project_id: String,
    },
    #[error("Serialization error: {0}")]
    Serialization(String),
}
