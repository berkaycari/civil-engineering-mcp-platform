//! P6-H5: Recurring project-controls workflow (baselines, progress updates,
//! schedule health audit, and structured variance reporting).

use crate::activity::{Activity, ActivityStatus, PercentComplete, PercentCompleteType};
use crate::constraints::ScheduleConstraint;
use crate::cost::{CostAmount, ExactDecimal};
use crate::dependency::Dependency;
use crate::ids::{ActivityId, ProjectId};
use crate::project::Project;
use crate::result::ScheduleCalculationResult;
use crate::time::{ScheduleDateTime, ScheduleDuration, SECONDS_PER_HOUR};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

pub const PROJECT_CONTROLS_SCHEMA_VERSION: &str = "cemp.schedule.project_controls.v1";

#[derive(Debug, Error)]
pub enum ProjectControlsError {
    #[error("project mismatch: expected `{expected}`, got `{actual}`")]
    ProjectMismatch { expected: String, actual: String },
    #[error("preview contains {blocking_count} unapproved blocking finding(s)")]
    UnapprovedBlockingFindings { blocking_count: usize },
    #[error("preview hash mismatch: expected `{expected}`, got `{actual}`")]
    PreviewHashMismatch { expected: String, actual: String },
    #[error("invalid progress update for `{activity_id}`: {reason}")]
    InvalidProgressUpdate { activity_id: String, reason: String },
    #[error("serialization failed: {0}")]
    Serialization(String),
}

/// Role of an immutable schedule snapshot under a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotRole {
    Baseline,
    Current,
    Forecast,
}

/// Named baseline assignment bound to an immutable snapshot SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BaselineAssignment {
    pub baseline_id: String,
    pub baseline_name: String,
    pub project_id: ProjectId,
    pub snapshot_sha256: String,
    pub assigned_at_utc: String,
    pub evidence_note: String,
}

/// Immutable baseline, current, or forecast snapshot record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduleSnapshotRecord {
    pub schema_version: String,
    pub snapshot_id: String,
    pub role: SnapshotRole,
    pub revision: u64,
    pub project: Project,
    pub activities: Vec<Activity>,
    pub dependencies: Vec<Dependency>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<ScheduleConstraint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculation_result: Option<ScheduleCalculationResult>,
    pub snapshot_sha256: String,
}

#[derive(Serialize)]
struct SnapshotHashPayload<'a> {
    role: SnapshotRole,
    revision: u64,
    project: &'a Project,
    activities: &'a [Activity],
    dependencies: &'a [Dependency],
    constraints: &'a [ScheduleConstraint],
}

/// Computes a deterministic SHA-256 digest for a snapshot's canonical contents.
pub fn compute_snapshot_sha256(
    role: SnapshotRole,
    revision: u64,
    project: &Project,
    activities: &[Activity],
    dependencies: &[Dependency],
    constraints: &[ScheduleConstraint],
) -> Result<String, ProjectControlsError> {
    let payload = SnapshotHashPayload {
        role,
        revision,
        project,
        activities,
        dependencies,
        constraints,
    };
    let json = serde_json::to_vec(&payload)
        .map_err(|err| ProjectControlsError::Serialization(err.to_string()))?;
    let digest = Sha256::digest(&json);
    Ok(hex::encode(digest))
}

/// Registers an immutable snapshot and binds its canonical SHA-256 hash.
#[allow(clippy::too_many_arguments)]
pub fn register_schedule_snapshot(
    snapshot_id: impl Into<String>,
    role: SnapshotRole,
    revision: u64,
    project: Project,
    activities: Vec<Activity>,
    dependencies: Vec<Dependency>,
    constraints: Vec<ScheduleConstraint>,
    calculation_result: Option<ScheduleCalculationResult>,
) -> Result<ScheduleSnapshotRecord, ProjectControlsError> {
    let snapshot_sha256 = compute_snapshot_sha256(
        role,
        revision,
        &project,
        &activities,
        &dependencies,
        &constraints,
    )?;
    Ok(ScheduleSnapshotRecord {
        schema_version: PROJECT_CONTROLS_SCHEMA_VERSION.to_string(),
        snapshot_id: snapshot_id.into(),
        role,
        revision,
        project,
        activities,
        dependencies,
        constraints,
        calculation_result,
        snapshot_sha256,
    })
}

/// Creates a named baseline assignment bound to an immutable baseline snapshot.
pub fn assign_named_baseline(
    baseline_id: impl Into<String>,
    baseline_name: impl Into<String>,
    baseline_snapshot: &ScheduleSnapshotRecord,
    assigned_at_utc: impl Into<String>,
    evidence_note: impl Into<String>,
) -> BaselineAssignment {
    BaselineAssignment {
        baseline_id: baseline_id.into(),
        baseline_name: baseline_name.into(),
        project_id: baseline_snapshot.project.project_id.clone(),
        snapshot_sha256: baseline_snapshot.snapshot_sha256.clone(),
        assigned_at_utc: assigned_at_utc.into(),
        evidence_note: evidence_note.into(),
    }
}

/// Approved ID remap rule from a baseline activity ID to one or more current IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityRemapRule {
    pub baseline_activity_id: String,
    pub target_activity_ids: Vec<String>,
    pub approval_note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IdentityMatchKind {
    ExactMatch,
    ApprovedRemap,
    AmbiguousMatch,
    Added,
    Removed,
    Split,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityIdentityMatch {
    pub match_kind: IdentityMatchKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_activity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub current_activity_ids: Vec<String>,
    pub detail: String,
}

/// Reconciles activity identities between a baseline snapshot and a current snapshot.
pub fn reconcile_snapshot_identities(
    baseline: &ScheduleSnapshotRecord,
    current: &ScheduleSnapshotRecord,
    remap_rules: &[ActivityRemapRule],
) -> Vec<ActivityIdentityMatch> {
    let base_by_id: BTreeMap<&str, &Activity> = baseline
        .activities
        .iter()
        .map(|a| (a.activity_id.as_str(), a))
        .collect();
    let curr_by_id: BTreeMap<&str, &Activity> = current
        .activities
        .iter()
        .map(|a| (a.activity_id.as_str(), a))
        .collect();

    let mut curr_by_code: BTreeMap<&str, Vec<&Activity>> = BTreeMap::new();
    for act in &current.activities {
        curr_by_code
            .entry(act.activity_code.as_str())
            .or_default()
            .push(act);
    }

    let remap_by_base: BTreeMap<&str, &ActivityRemapRule> = remap_rules
        .iter()
        .map(|r| (r.baseline_activity_id.as_str(), r))
        .collect();

    let mut matched_curr_ids: BTreeSet<String> = BTreeSet::new();
    let mut matches = Vec::new();

    for base_act in &baseline.activities {
        let base_id = base_act.activity_id.as_str();
        if let Some(rule) = remap_by_base.get(base_id) {
            let valid_targets: Vec<String> = rule
                .target_activity_ids
                .iter()
                .filter(|id| curr_by_id.contains_key(id.as_str()))
                .cloned()
                .collect();
            for id in &valid_targets {
                matched_curr_ids.insert(id.clone());
            }
            let kind = if valid_targets.len() > 1 {
                IdentityMatchKind::Split
            } else if valid_targets.len() == 1 {
                IdentityMatchKind::ApprovedRemap
            } else {
                IdentityMatchKind::Removed
            };
            matches.push(ActivityIdentityMatch {
                match_kind: kind,
                baseline_activity_id: Some(base_id.to_string()),
                current_activity_ids: valid_targets,
                detail: rule.approval_note.clone(),
            });
            continue;
        }

        if curr_by_id.contains_key(base_id) {
            matched_curr_ids.insert(base_id.to_string());
            matches.push(ActivityIdentityMatch {
                match_kind: IdentityMatchKind::ExactMatch,
                baseline_activity_id: Some(base_id.to_string()),
                current_activity_ids: vec![base_id.to_string()],
                detail: "Matched by immutable activity_id".to_string(),
            });
            continue;
        }

        if let Some(code_hits) = curr_by_code.get(base_act.activity_code.as_str()) {
            let ids: Vec<String> = code_hits
                .iter()
                .map(|a| a.activity_id.as_str().to_string())
                .collect();
            for id in &ids {
                matched_curr_ids.insert(id.clone());
            }
            matches.push(ActivityIdentityMatch {
                match_kind: IdentityMatchKind::AmbiguousMatch,
                baseline_activity_id: Some(base_id.to_string()),
                current_activity_ids: ids,
                detail: format!(
                    "Original activity_id `{base_id}` missing; matched {} candidate(s) via activity_code `{}` requiring approval",
                    code_hits.len(),
                    base_act.activity_code
                ),
            });
            continue;
        }

        matches.push(ActivityIdentityMatch {
            match_kind: IdentityMatchKind::Removed,
            baseline_activity_id: Some(base_id.to_string()),
            current_activity_ids: Vec::new(),
            detail: "Baseline activity absent in current snapshot".to_string(),
        });
    }

    for curr_act in &current.activities {
        let curr_id = curr_act.activity_id.as_str();
        if !matched_curr_ids.contains(curr_id) && !base_by_id.contains_key(curr_id) {
            matches.push(ActivityIdentityMatch {
                match_kind: IdentityMatchKind::Added,
                baseline_activity_id: None,
                current_activity_ids: vec![curr_id.to_string()],
                detail: "Added in current snapshot".to_string(),
            });
        }
    }

    matches
}

/// Typed progress update record sourced from JSON or validated Excel rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProgressUpdateRecord {
    pub activity_id: String,
    pub target_status: ActivityStatus,
    pub percent_complete: PercentComplete,
    pub percent_complete_type: PercentCompleteType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_start: Option<ScheduleDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_finish: Option<ScheduleDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_duration_hours: Option<ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_row: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_digest: Option<String>,
}

/// Reporting policy governing periodic progress updates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProgressUpdatePolicy {
    pub allow_progress_regression: bool,
    pub allow_out_of_sequence: bool,
    pub strict_actuals_before_data_date: bool,
}

impl Default for ProgressUpdatePolicy {
    fn default() -> Self {
        Self {
            allow_progress_regression: false,
            allow_out_of_sequence: false,
            strict_actuals_before_data_date: true,
        }
    }
}

/// Explicit operator exception allowing a flagged progress finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovedProgressException {
    pub activity_id: String,
    pub code: String,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProgressFindingSeverity {
    Blocking,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProgressUpdateFinding {
    pub activity_id: String,
    pub code: String,
    pub severity: ProgressFindingSeverity,
    pub approved_by_exception: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProgressActivityDelta {
    pub activity_id: String,
    pub previous_status: ActivityStatus,
    pub new_status: ActivityStatus,
    pub previous_percent: ExactDecimal,
    pub new_percent: ExactDecimal,
    pub percent_complete_type: PercentCompleteType,
    pub previous_remaining_hours: ExactDecimal,
    pub new_remaining_hours: ExactDecimal,
    pub is_milestone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProgressUpdatePreview {
    pub schema_version: String,
    pub project_id: ProjectId,
    pub source_snapshot_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_data_date: Option<ScheduleDateTime>,
    pub new_data_date: ScheduleDateTime,
    pub impacted_milestone_ids: Vec<String>,
    pub deltas: Vec<ProgressActivityDelta>,
    pub findings: Vec<ProgressUpdateFinding>,
    pub unapproved_blocking_count: usize,
    pub preview_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProgressUpdateApplied {
    pub preview_sha256: String,
    pub updated_snapshot: ScheduleSnapshotRecord,
    pub applied_activity_ids: Vec<String>,
    pub retained_exceptions: Vec<ApprovedProgressException>,
}

fn duration_to_hours(dur: ScheduleDuration) -> ExactDecimal {
    ExactDecimal::from_i64(dur.ticks() / SECONDS_PER_HOUR)
}

fn schedule_dt_epoch_seconds(dt: &ScheduleDateTime) -> Option<i64> {
    match dt {
        ScheduleDateTime::Utc(ts) => Some(ts.0.timestamp()),
        ScheduleDateTime::LocalDateTime { date_time, .. } => {
            Some(date_time.0.and_utc().timestamp())
        }
        ScheduleDateTime::DateOnly(d) => {
            d.0.and_hms_opt(0, 0, 0)
                .map(|ndt| ndt.and_utc().timestamp())
        }
    }
}

fn dt_is_after(lhs: &ScheduleDateTime, rhs: &ScheduleDateTime) -> bool {
    match (
        schedule_dt_epoch_seconds(lhs),
        schedule_dt_epoch_seconds(rhs),
    ) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn dt_is_before(lhs: &ScheduleDateTime, rhs: &ScheduleDateTime) -> bool {
    match (
        schedule_dt_epoch_seconds(lhs),
        schedule_dt_epoch_seconds(rhs),
    ) {
        (Some(a), Some(b)) => a < b,
        _ => false,
    }
}

fn is_exception_approved(
    exceptions: &[ApprovedProgressException],
    activity_id: &str,
    code: &str,
) -> bool {
    exceptions
        .iter()
        .any(|e| e.activity_id == activity_id && e.code == code)
}

/// Previews periodic progress updates, flagging regressions, duplicates, impossible sequences,
/// out-of-sequence progress, and data-date policy violations.
pub fn preview_progress_updates(
    current: &ScheduleSnapshotRecord,
    new_data_date: ScheduleDateTime,
    updates: &[ProgressUpdateRecord],
    policy: &ProgressUpdatePolicy,
    exceptions: &[ApprovedProgressException],
) -> Result<ProgressUpdatePreview, ProjectControlsError> {
    let act_map: BTreeMap<&str, &Activity> = current
        .activities
        .iter()
        .map(|a| (a.activity_id.as_str(), a))
        .collect();

    let mut seen_updates: BTreeMap<&str, Vec<&ProgressUpdateRecord>> = BTreeMap::new();
    for upd in updates {
        seen_updates
            .entry(upd.activity_id.as_str())
            .or_default()
            .push(upd);
    }

    let mut findings = Vec::new();
    let mut deltas = Vec::new();
    let mut impacted_milestones = BTreeSet::new();

    // Precompute predecessors per activity for out-of-sequence checks.
    let mut preds: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for dep in &current.dependencies {
        preds
            .entry(dep.successor_activity_id.as_str())
            .or_default()
            .push(dep.predecessor_activity_id.as_str());
    }

    for (act_id, group) in &seen_updates {
        if group.len() > 1 {
            let conflicting = group.windows(2).any(|w| {
                w[0].percent_complete != w[1].percent_complete
                    || w[0].target_status != w[1].target_status
                    || w[0].remaining_duration_hours != w[1].remaining_duration_hours
            });
            let code = if conflicting {
                "CONFLICTING_DUPLICATE_UPDATE"
            } else {
                "DUPLICATE_UPDATE_ROW"
            };
            findings.push(ProgressUpdateFinding {
                activity_id: (*act_id).to_string(),
                code: code.to_string(),
                severity: ProgressFindingSeverity::Blocking,
                approved_by_exception: is_exception_approved(exceptions, act_id, code),
                message: format!(
                    "Found {} update rows for `{act_id}` (conflicting={conflicting})",
                    group.len()
                ),
            });
        }

        let upd = group[0];
        let Some(act) = act_map.get(act_id) else {
            findings.push(ProgressUpdateFinding {
                activity_id: (*act_id).to_string(),
                code: "UNKNOWN_ACTIVITY".to_string(),
                severity: ProgressFindingSeverity::Blocking,
                approved_by_exception: false,
                message: format!("Activity `{act_id}` not found in current snapshot"),
            });
            continue;
        };

        if !upd.percent_complete.is_within_bounds() {
            findings.push(ProgressUpdateFinding {
                activity_id: (*act_id).to_string(),
                code: "INVALID_PERCENT_BOUNDS".to_string(),
                severity: ProgressFindingSeverity::Blocking,
                approved_by_exception: false,
                message: "Percent complete must be within [0, 100]".to_string(),
            });
        }

        let prev_pct = act
            .percent_complete
            .map(|p| p.0)
            .unwrap_or(ExactDecimal::ZERO);
        if !policy.allow_progress_regression && upd.percent_complete.0 < prev_pct {
            let code = "PROGRESS_REGRESSION";
            findings.push(ProgressUpdateFinding {
                activity_id: (*act_id).to_string(),
                code: code.to_string(),
                severity: ProgressFindingSeverity::Blocking,
                approved_by_exception: is_exception_approved(exceptions, act_id, code),
                message: format!(
                    "Percent complete regressed from {} to {}",
                    prev_pct, upd.percent_complete.0
                ),
            });
        }

        if let (Some(as_dt), Some(af_dt)) = (&upd.actual_start, &upd.actual_finish) {
            if dt_is_before(af_dt, as_dt) {
                findings.push(ProgressUpdateFinding {
                    activity_id: (*act_id).to_string(),
                    code: "IMPOSSIBLE_ACTUAL_SEQUENCE".to_string(),
                    severity: ProgressFindingSeverity::Blocking,
                    approved_by_exception: false,
                    message: "actual_finish precedes actual_start".to_string(),
                });
            }
        }

        if policy.strict_actuals_before_data_date {
            if let Some(as_dt) = &upd.actual_start {
                if dt_is_after(as_dt, &new_data_date) {
                    let code = "ACTUAL_START_AFTER_DATA_DATE";
                    findings.push(ProgressUpdateFinding {
                        activity_id: (*act_id).to_string(),
                        code: code.to_string(),
                        severity: ProgressFindingSeverity::Blocking,
                        approved_by_exception: is_exception_approved(exceptions, act_id, code),
                        message: "actual_start exceeds new data date".to_string(),
                    });
                }
            }
            if let Some(af_dt) = &upd.actual_finish {
                if dt_is_after(af_dt, &new_data_date) {
                    let code = "ACTUAL_FINISH_AFTER_DATA_DATE";
                    findings.push(ProgressUpdateFinding {
                        activity_id: (*act_id).to_string(),
                        code: code.to_string(),
                        severity: ProgressFindingSeverity::Blocking,
                        approved_by_exception: is_exception_approved(exceptions, act_id, code),
                        message: "actual_finish exceeds new data date".to_string(),
                    });
                }
            }
        }

        if upd.target_status == ActivityStatus::Completed {
            if let Some(rem) = upd.remaining_duration_hours {
                if rem > ExactDecimal::ZERO {
                    let code = "COMPLETED_WITH_REMAINING_DURATION";
                    findings.push(ProgressUpdateFinding {
                        activity_id: (*act_id).to_string(),
                        code: code.to_string(),
                        severity: ProgressFindingSeverity::Blocking,
                        approved_by_exception: is_exception_approved(exceptions, act_id, code),
                        message: "Completed activity cannot have remaining_duration_hours > 0"
                            .to_string(),
                    });
                }
            }
        }

        if !policy.allow_out_of_sequence
            && matches!(
                upd.target_status,
                ActivityStatus::InProgress | ActivityStatus::Completed
            )
        {
            if let Some(pred_ids) = preds.get(act_id) {
                for pid in pred_ids {
                    // Check if predecessor is updated to Completed in the same batch or already Completed.
                    let pred_completed_in_batch = seen_updates
                        .get(pid)
                        .and_then(|g| g.first())
                        .is_some_and(|u| u.target_status == ActivityStatus::Completed);
                    let pred_completed_already = act_map
                        .get(pid)
                        .is_some_and(|p| p.status == ActivityStatus::Completed);
                    if !pred_completed_in_batch && !pred_completed_already {
                        let code = "OUT_OF_SEQUENCE_PROGRESS";
                        findings.push(ProgressUpdateFinding {
                            activity_id: (*act_id).to_string(),
                            code: code.to_string(),
                            severity: ProgressFindingSeverity::Blocking,
                            approved_by_exception: is_exception_approved(exceptions, act_id, code),
                            message: format!(
                                "Activity `{act_id}` progressed before predecessor `{pid}` completed"
                            ),
                        });
                    }
                }
            }
        }

        let prev_rem = act
            .remaining_duration
            .map(duration_to_hours)
            .unwrap_or_else(|| duration_to_hours(act.original_duration));
        let new_rem = upd.remaining_duration_hours.unwrap_or(prev_rem);
        let is_milestone = act.activity_type.is_milestone();
        if is_milestone {
            impacted_milestones.insert((*act_id).to_string());
        }

        deltas.push(ProgressActivityDelta {
            activity_id: (*act_id).to_string(),
            previous_status: act.status,
            new_status: upd.target_status,
            previous_percent: prev_pct,
            new_percent: upd.percent_complete.0,
            percent_complete_type: upd.percent_complete_type,
            previous_remaining_hours: prev_rem,
            new_remaining_hours: new_rem,
            is_milestone,
        });
    }

    let unapproved_blocking_count = findings
        .iter()
        .filter(|f| f.severity == ProgressFindingSeverity::Blocking && !f.approved_by_exception)
        .count();

    let preview_payload =
        serde_json::to_vec(&(&current.snapshot_sha256, &new_data_date, &deltas, &findings))
            .map_err(|err| ProjectControlsError::Serialization(err.to_string()))?;
    let preview_sha256 = hex::encode(Sha256::digest(preview_payload));

    Ok(ProgressUpdatePreview {
        schema_version: PROJECT_CONTROLS_SCHEMA_VERSION.to_string(),
        project_id: current.project.project_id.clone(),
        source_snapshot_sha256: current.snapshot_sha256.clone(),
        previous_data_date: current.project.data_date.clone(),
        new_data_date,
        impacted_milestone_ids: impacted_milestones.into_iter().collect(),
        deltas,
        findings,
        unapproved_blocking_count,
        preview_sha256,
    })
}

/// Applies a verified progress preview to produce a new immutable current snapshot revision.
pub fn apply_progress_updates(
    current: &ScheduleSnapshotRecord,
    preview: &ProgressUpdatePreview,
    updates: &[ProgressUpdateRecord],
    exceptions: &[ApprovedProgressException],
    next_snapshot_id: impl Into<String>,
) -> Result<ProgressUpdateApplied, ProjectControlsError> {
    if preview.project_id != current.project.project_id {
        return Err(ProjectControlsError::ProjectMismatch {
            expected: current.project.project_id.as_str().to_string(),
            actual: preview.project_id.as_str().to_string(),
        });
    }
    if preview.source_snapshot_sha256 != current.snapshot_sha256 {
        return Err(ProjectControlsError::PreviewHashMismatch {
            expected: current.snapshot_sha256.clone(),
            actual: preview.source_snapshot_sha256.clone(),
        });
    }
    if preview.unapproved_blocking_count > 0 {
        return Err(ProjectControlsError::UnapprovedBlockingFindings {
            blocking_count: preview.unapproved_blocking_count,
        });
    }

    let upd_by_id: BTreeMap<&str, &ProgressUpdateRecord> = updates
        .iter()
        .map(|u| (u.activity_id.as_str(), u))
        .collect();

    let mut updated_activities = current.activities.clone();
    let mut applied_ids = Vec::new();
    for act in &mut updated_activities {
        if let Some(upd) = upd_by_id.get(act.activity_id.as_str()) {
            act.status = upd.target_status;
            act.percent_complete = Some(upd.percent_complete);
            act.percent_complete_type = upd.percent_complete_type;
            if upd.actual_start.is_some() {
                act.actual_start = upd.actual_start.clone();
            }
            if upd.actual_finish.is_some() {
                act.actual_finish = upd.actual_finish.clone();
            }
            if let Some(rem_hours) = upd.remaining_duration_hours {
                let hours_i64 = rem_hours.mantissa() as i64;
                if let Ok(dur) = ScheduleDuration::from_hours(hours_i64) {
                    act.remaining_duration = Some(dur);
                }
            }
            applied_ids.push(act.activity_id.as_str().to_string());
        }
    }

    let mut updated_project = current.project.clone();
    updated_project.data_date = Some(preview.new_data_date.clone());

    let updated_snapshot = register_schedule_snapshot(
        next_snapshot_id,
        SnapshotRole::Current,
        current.revision + 1,
        updated_project,
        updated_activities,
        current.dependencies.clone(),
        current.constraints.clone(),
        None,
    )?;

    Ok(ProgressUpdateApplied {
        preview_sha256: preview.preview_sha256.clone(),
        updated_snapshot,
        applied_activity_ids: applied_ids,
        retained_exceptions: exceptions.to_vec(),
    })
}

/// Configurable thresholds for P6-H5 schedule health audit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduleHealthConfig {
    pub max_lag_hours: ExactDecimal,
    pub high_float_hours: ExactDecimal,
    pub allow_negative_float: bool,
    pub exclude_milestones_from_dangling: bool,
    pub material_variance_hours: ExactDecimal,
}

impl Default for ScheduleHealthConfig {
    fn default() -> Self {
        Self {
            max_lag_hours: ExactDecimal::from_i64(40),
            high_float_hours: ExactDecimal::from_i64(352),
            allow_negative_float: false,
            exclude_milestones_from_dangling: true,
            material_variance_hours: ExactDecimal::from_i64(16),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HealthSeverity {
    Pass,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduleHealthFinding {
    pub rule_id: String,
    pub rule_version: String,
    pub severity: HealthSeverity,
    pub scope: String,
    pub units: String,
    pub numerator: usize,
    pub denominator: usize,
    pub threshold: String,
    pub affected_ids: Vec<String>,
    pub exclusions: Vec<String>,
    pub supporting_values: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduleHealthReport {
    pub schema_version: String,
    pub project_id: ProjectId,
    pub snapshot_sha256: String,
    pub findings: Vec<ScheduleHealthFinding>,
}

/// Runs GAO / P6 Check Schedule style health checks on a snapshot (with optional baseline).
pub fn run_schedule_health_audit(
    current: &ScheduleSnapshotRecord,
    baseline: Option<&ScheduleSnapshotRecord>,
    config: &ScheduleHealthConfig,
) -> ScheduleHealthReport {
    let total_activities = current.activities.len();
    let mut has_pred = BTreeSet::new();
    let mut has_succ = BTreeSet::new();
    for dep in &current.dependencies {
        has_pred.insert(dep.successor_activity_id.as_str());
        has_succ.insert(dep.predecessor_activity_id.as_str());
    }

    let mut dangling_ids = Vec::new();
    let mut dangling_exclusions = Vec::new();
    for act in &current.activities {
        let id = act.activity_id.as_str();
        if config.exclude_milestones_from_dangling && act.activity_type.is_milestone() {
            dangling_exclusions.push(id.to_string());
            continue;
        }
        if !has_pred.contains(id) || !has_succ.contains(id) {
            dangling_ids.push(id.to_string());
        }
    }

    let mut excessive_lag_ids = Vec::new();
    let mut lag_values = BTreeMap::new();
    for dep in &current.dependencies {
        let lag_h = ExactDecimal::from_i64(dep.lag.ticks() / SECONDS_PER_HOUR);
        if lag_h < ExactDecimal::ZERO || lag_h > config.max_lag_hours {
            let key = format!(
                "{}->{}",
                dep.predecessor_activity_id.as_str(),
                dep.successor_activity_id.as_str()
            );
            lag_values.insert(key.clone(), format!("{lag_h}h"));
            excessive_lag_ids.push(key);
        }
    }

    let mut constraint_ids = Vec::new();
    let mut constraint_values = BTreeMap::new();
    for c in &current.constraints {
        let id = format!("{:?}", c.scope);
        constraint_ids.push(id.clone());
        constraint_values.insert(id, format!("{:?}/{:?}", c.strength, c.constraint_type));
    }

    let mut neg_float_ids = Vec::new();
    let mut high_float_ids = Vec::new();
    let mut float_values = BTreeMap::new();
    if let Some(calc) = &current.calculation_result {
        for (aid, res) in &calc.activity_results {
            let tf_hours = ExactDecimal::from_i64(res.total_float.ticks() / SECONDS_PER_HOUR);
            if !config.allow_negative_float && tf_hours < ExactDecimal::ZERO {
                neg_float_ids.push(aid.as_str().to_string());
                float_values.insert(aid.as_str().to_string(), format!("{tf_hours}h"));
            } else if tf_hours > config.high_float_hours {
                high_float_ids.push(aid.as_str().to_string());
                float_values.insert(aid.as_str().to_string(), format!("{tf_hours}h"));
            }
        }
    }

    let act_status: BTreeMap<&str, ActivityStatus> = current
        .activities
        .iter()
        .map(|a| (a.activity_id.as_str(), a.status))
        .collect();
    let mut oos_ids = Vec::new();
    for dep in &current.dependencies {
        let succ_started = act_status
            .get(dep.successor_activity_id.as_str())
            .is_some_and(|s| matches!(s, ActivityStatus::InProgress | ActivityStatus::Completed));
        let pred_done = act_status
            .get(dep.predecessor_activity_id.as_str())
            .is_some_and(|s| *s == ActivityStatus::Completed);
        if succ_started && !pred_done {
            oos_ids.push(dep.successor_activity_id.as_str().to_string());
        }
    }

    let mut overdue_milestones = Vec::new();
    if let Some(dd) = &current.project.data_date {
        for act in &current.activities {
            if act.activity_type.is_milestone()
                && act.status != ActivityStatus::Completed
                && act
                    .planned_finish
                    .as_ref()
                    .is_some_and(|pf| dt_is_before(pf, dd))
            {
                overdue_milestones.push(act.activity_id.as_str().to_string());
            }
        }
    }

    let mut baseline_gap_ids = Vec::new();
    let mut material_var_ids = Vec::new();
    if let Some(base) = baseline {
        let base_map: BTreeMap<&str, &Activity> = base
            .activities
            .iter()
            .map(|a| (a.activity_id.as_str(), a))
            .collect();
        for act in &current.activities {
            let Some(b) = base_map.get(act.activity_id.as_str()) else {
                baseline_gap_ids.push(act.activity_id.as_str().to_string());
                continue;
            };
            let base_h = duration_to_hours(b.original_duration);
            let curr_h = act
                .remaining_duration
                .map(duration_to_hours)
                .unwrap_or_else(|| duration_to_hours(act.original_duration));
            let diff = curr_h
                .checked_sub(base_h)
                .map(|d| {
                    if d.is_negative() {
                        ExactDecimal::ZERO.checked_sub(d).unwrap_or(d)
                    } else {
                        d
                    }
                })
                .unwrap_or(ExactDecimal::ZERO);
            if diff > config.material_variance_hours {
                material_var_ids.push(act.activity_id.as_str().to_string());
            }
        }
    }

    let mut findings = vec![
        ScheduleHealthFinding {
            rule_id: "HEALTH.DANGLING_LOGIC".to_string(),
            rule_version: "1.0.0".to_string(),
            severity: if dangling_ids.is_empty() {
                HealthSeverity::Pass
            } else {
                HealthSeverity::Warning
            },
            scope: "activities".to_string(),
            units: "count".to_string(),
            numerator: dangling_ids.len(),
            denominator: total_activities.saturating_sub(dangling_exclusions.len()),
            threshold: "0 dangling non-milestone activities".to_string(),
            affected_ids: dangling_ids,
            exclusions: dangling_exclusions,
            supporting_values: BTreeMap::new(),
        },
        ScheduleHealthFinding {
            rule_id: "HEALTH.EXCESSIVE_OR_NEGATIVE_LAG".to_string(),
            rule_version: "1.0.0".to_string(),
            severity: if excessive_lag_ids.is_empty() {
                HealthSeverity::Pass
            } else {
                HealthSeverity::Warning
            },
            scope: "dependencies".to_string(),
            units: "hours".to_string(),
            numerator: excessive_lag_ids.len(),
            denominator: current.dependencies.len(),
            threshold: format!("0 <= lag <= {}h", config.max_lag_hours),
            affected_ids: excessive_lag_ids,
            exclusions: Vec::new(),
            supporting_values: lag_values,
        },
        ScheduleHealthFinding {
            rule_id: "HEALTH.CONSTRAINTS".to_string(),
            rule_version: "1.0.0".to_string(),
            severity: if constraint_ids.is_empty() {
                HealthSeverity::Pass
            } else {
                HealthSeverity::Warning
            },
            scope: "constraints".to_string(),
            units: "count".to_string(),
            numerator: constraint_ids.len(),
            denominator: total_activities,
            threshold: "minimize hard/soft constraints".to_string(),
            affected_ids: constraint_ids,
            exclusions: Vec::new(),
            supporting_values: constraint_values,
        },
        ScheduleHealthFinding {
            rule_id: "HEALTH.NEGATIVE_FLOAT".to_string(),
            rule_version: "1.0.0".to_string(),
            severity: if neg_float_ids.is_empty() {
                HealthSeverity::Pass
            } else {
                HealthSeverity::Error
            },
            scope: "activities".to_string(),
            units: "hours".to_string(),
            numerator: neg_float_ids.len(),
            denominator: total_activities,
            threshold: "total_float >= 0h".to_string(),
            affected_ids: neg_float_ids,
            exclusions: Vec::new(),
            supporting_values: float_values.clone(),
        },
        ScheduleHealthFinding {
            rule_id: "HEALTH.HIGH_FLOAT".to_string(),
            rule_version: "1.0.0".to_string(),
            severity: if high_float_ids.is_empty() {
                HealthSeverity::Pass
            } else {
                HealthSeverity::Warning
            },
            scope: "activities".to_string(),
            units: "hours".to_string(),
            numerator: high_float_ids.len(),
            denominator: total_activities,
            threshold: format!("total_float <= {}h", config.high_float_hours),
            affected_ids: high_float_ids,
            exclusions: Vec::new(),
            supporting_values: float_values,
        },
        ScheduleHealthFinding {
            rule_id: "HEALTH.OUT_OF_SEQUENCE".to_string(),
            rule_version: "1.0.0".to_string(),
            severity: if oos_ids.is_empty() {
                HealthSeverity::Pass
            } else {
                HealthSeverity::Warning
            },
            scope: "dependencies".to_string(),
            units: "count".to_string(),
            numerator: oos_ids.len(),
            denominator: current.dependencies.len(),
            threshold: "0 out-of-sequence progressions".to_string(),
            affected_ids: oos_ids,
            exclusions: Vec::new(),
            supporting_values: BTreeMap::new(),
        },
        ScheduleHealthFinding {
            rule_id: "HEALTH.OVERDUE_MILESTONES".to_string(),
            rule_version: "1.0.0".to_string(),
            severity: if overdue_milestones.is_empty() {
                HealthSeverity::Pass
            } else {
                HealthSeverity::Error
            },
            scope: "milestones".to_string(),
            units: "count".to_string(),
            numerator: overdue_milestones.len(),
            denominator: current
                .activities
                .iter()
                .filter(|a| a.activity_type.is_milestone())
                .count(),
            threshold: "0 incomplete milestones prior to data_date".to_string(),
            affected_ids: overdue_milestones,
            exclusions: Vec::new(),
            supporting_values: BTreeMap::new(),
        },
    ];

    if baseline.is_some() {
        findings.push(ScheduleHealthFinding {
            rule_id: "HEALTH.BASELINE_GAPS".to_string(),
            rule_version: "1.0.0".to_string(),
            severity: if baseline_gap_ids.is_empty() {
                HealthSeverity::Pass
            } else {
                HealthSeverity::Warning
            },
            scope: "activities".to_string(),
            units: "count".to_string(),
            numerator: baseline_gap_ids.len(),
            denominator: total_activities,
            threshold: "0 unmapped activities".to_string(),
            affected_ids: baseline_gap_ids,
            exclusions: Vec::new(),
            supporting_values: BTreeMap::new(),
        });
        findings.push(ScheduleHealthFinding {
            rule_id: "HEALTH.MATERIAL_VARIANCE".to_string(),
            rule_version: "1.0.0".to_string(),
            severity: if material_var_ids.is_empty() {
                HealthSeverity::Pass
            } else {
                HealthSeverity::Warning
            },
            scope: "activities".to_string(),
            units: "hours".to_string(),
            numerator: material_var_ids.len(),
            denominator: total_activities,
            threshold: format!("|delta_hours| <= {}", config.material_variance_hours),
            affected_ids: material_var_ids,
            exclusions: Vec::new(),
            supporting_values: BTreeMap::new(),
        });
    }

    ScheduleHealthReport {
        schema_version: PROJECT_CONTROLS_SCHEMA_VERSION.to_string(),
        project_id: current.project.project_id.clone(),
        snapshot_sha256: current.snapshot_sha256.clone(),
        findings,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VarianceRowClassification {
    Matched,
    Remapped,
    Unmatched,
    ApprovedOverride,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VarianceReportRow {
    pub activity_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_activity_id: Option<String>,
    pub classification: VarianceRowClassification,
    pub is_milestone: bool,
    pub baseline_planned_duration_hours: ExactDecimal,
    pub actual_duration_hours: ExactDecimal,
    pub remaining_duration_hours: ExactDecimal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_finish: Option<ScheduleDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_finish: Option<ScheduleDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_slip_hours: Option<ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_float_delta_hours: Option<ExactDecimal>,
    pub critical_status_changed: bool,
    pub cost_delta: ExactDecimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BaselineVarianceReport {
    pub schema_version: String,
    pub project_id: ProjectId,
    pub baseline_id: String,
    pub baseline_sha256: String,
    pub current_sha256: String,
    pub rows: Vec<VarianceReportRow>,
    pub unmatched_rows: Vec<VarianceReportRow>,
    pub override_rows: Vec<VarianceReportRow>,
}

fn cost_amount_decimal(cost: &CostAmount) -> ExactDecimal {
    match cost {
        CostAmount::Known(m) => m.amount,
        CostAmount::Unknown { .. } => ExactDecimal::ZERO,
    }
}

fn cpm_lookup(snap: &ScheduleSnapshotRecord, id: &str) -> Option<(ExactDecimal, bool)> {
    let calc = snap.calculation_result.as_ref()?;
    let aid = ActivityId::new(id).ok()?;
    let res = calc.activity_results.get(&aid)?;
    Some((
        ExactDecimal::from_i64(res.total_float.ticks() / SECONDS_PER_HOUR),
        res.is_critical,
    ))
}

/// Computes a structured variance report comparing `current` against `baseline_assignment`.
pub fn compute_baseline_variance_report(
    baseline: &ScheduleSnapshotRecord,
    baseline_assignment: &BaselineAssignment,
    current: &ScheduleSnapshotRecord,
    remap_rules: &[ActivityRemapRule],
    approved_overrides: &[ApprovedProgressException],
) -> BaselineVarianceReport {
    let base_by_id: BTreeMap<&str, &Activity> = baseline
        .activities
        .iter()
        .map(|a| (a.activity_id.as_str(), a))
        .collect();
    let curr_by_id: BTreeMap<&str, &Activity> = current
        .activities
        .iter()
        .map(|a| (a.activity_id.as_str(), a))
        .collect();

    let matches = reconcile_snapshot_identities(baseline, current, remap_rules);
    let override_ids: BTreeSet<&str> = approved_overrides
        .iter()
        .map(|e| e.activity_id.as_str())
        .collect();

    let mut rows = Vec::new();
    let mut unmatched_rows = Vec::new();
    let mut override_rows = Vec::new();

    for m in matches {
        match m.match_kind {
            IdentityMatchKind::ExactMatch | IdentityMatchKind::ApprovedRemap => {
                let Some(bid) = m.baseline_activity_id.as_deref() else {
                    continue;
                };
                let Some(cid) = m.current_activity_ids.first().map(String::as_str) else {
                    continue;
                };
                let (Some(b_act), Some(c_act)) = (base_by_id.get(bid), curr_by_id.get(cid)) else {
                    continue;
                };
                let base_h = duration_to_hours(b_act.original_duration);
                let act_h = c_act
                    .actual_duration
                    .map(duration_to_hours)
                    .unwrap_or(ExactDecimal::ZERO);
                let rem_h = c_act
                    .remaining_duration
                    .map(duration_to_hours)
                    .unwrap_or_else(|| duration_to_hours(c_act.original_duration));

                let (base_tf, base_crit) =
                    cpm_lookup(baseline, bid).unwrap_or((ExactDecimal::ZERO, false));
                let (curr_tf, curr_crit) =
                    cpm_lookup(current, cid).unwrap_or((ExactDecimal::ZERO, false));

                let classification = if override_ids.contains(cid) {
                    VarianceRowClassification::ApprovedOverride
                } else if m.match_kind == IdentityMatchKind::ApprovedRemap {
                    VarianceRowClassification::Remapped
                } else {
                    VarianceRowClassification::Matched
                };

                let base_total_cost = cost_amount_decimal(&b_act.budgeted_cost);
                let curr_total_cost = cost_amount_decimal(&c_act.actual_cost)
                    .checked_add(cost_amount_decimal(&c_act.remaining_cost))
                    .unwrap_or_else(|_| cost_amount_decimal(&c_act.actual_cost));
                let cost_delta = curr_total_cost
                    .checked_sub(base_total_cost)
                    .unwrap_or(ExactDecimal::ZERO);

                let finish_slip_hours = match (
                    &b_act.planned_finish,
                    &c_act.actual_finish,
                    &c_act.planned_finish,
                ) {
                    (Some(bf), Some(af), _) => {
                        match (schedule_dt_epoch_seconds(af), schedule_dt_epoch_seconds(bf)) {
                            (Some(a), Some(b)) => {
                                Some(ExactDecimal::from_i64((a - b) / SECONDS_PER_HOUR))
                            }
                            _ => None,
                        }
                    }
                    (Some(bf), None, Some(cf)) => {
                        match (schedule_dt_epoch_seconds(cf), schedule_dt_epoch_seconds(bf)) {
                            (Some(c), Some(b)) => {
                                Some(ExactDecimal::from_i64((c - b) / SECONDS_PER_HOUR))
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                };

                let row = VarianceReportRow {
                    activity_id: cid.to_string(),
                    baseline_activity_id: Some(bid.to_string()),
                    classification,
                    is_milestone: c_act.activity_type.is_milestone(),
                    baseline_planned_duration_hours: base_h,
                    actual_duration_hours: act_h,
                    remaining_duration_hours: rem_h,
                    baseline_finish: b_act.planned_finish.clone(),
                    current_finish: c_act
                        .actual_finish
                        .clone()
                        .or_else(|| c_act.planned_finish.clone()),
                    finish_slip_hours,
                    total_float_delta_hours: curr_tf.checked_sub(base_tf).ok(),
                    critical_status_changed: base_crit != curr_crit,
                    cost_delta,
                };
                if classification == VarianceRowClassification::ApprovedOverride {
                    override_rows.push(row.clone());
                }
                rows.push(row);
            }
            IdentityMatchKind::Added
            | IdentityMatchKind::Removed
            | IdentityMatchKind::AmbiguousMatch
            | IdentityMatchKind::Split => {
                let cid = m
                    .current_activity_ids
                    .first()
                    .cloned()
                    .or_else(|| m.baseline_activity_id.clone())
                    .unwrap_or_default();
                let act = curr_by_id.get(cid.as_str()).copied().or_else(|| {
                    m.baseline_activity_id
                        .as_deref()
                        .and_then(|bid| base_by_id.get(bid).copied())
                });
                let row = VarianceReportRow {
                    activity_id: cid,
                    baseline_activity_id: m.baseline_activity_id,
                    classification: VarianceRowClassification::Unmatched,
                    is_milestone: act.is_some_and(|a| a.activity_type.is_milestone()),
                    baseline_planned_duration_hours: ExactDecimal::ZERO,
                    actual_duration_hours: ExactDecimal::ZERO,
                    remaining_duration_hours: act
                        .and_then(|a| a.remaining_duration)
                        .map(duration_to_hours)
                        .unwrap_or(ExactDecimal::ZERO),
                    baseline_finish: None,
                    current_finish: None,
                    finish_slip_hours: None,
                    total_float_delta_hours: None,
                    critical_status_changed: false,
                    cost_delta: ExactDecimal::ZERO,
                };
                unmatched_rows.push(row);
            }
        }
    }

    BaselineVarianceReport {
        schema_version: PROJECT_CONTROLS_SCHEMA_VERSION.to_string(),
        project_id: current.project.project_id.clone(),
        baseline_id: baseline_assignment.baseline_id.clone(),
        baseline_sha256: baseline_assignment.snapshot_sha256.clone(),
        current_sha256: current.snapshot_sha256.clone(),
        rows,
        unmatched_rows,
        override_rows,
    }
}
