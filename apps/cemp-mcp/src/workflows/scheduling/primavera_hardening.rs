//! MCP handlers exposing Primavera P6 hardening capabilities (`P6-H3`, `P6-H5`,
//! `P6-H9`, `P6-H10`, `P6-H11`, `P6-H12`) under `McpProfile::Schedule`.

use super::{
    encode_tool_outcome, read_bounded_workspace_bytes, resolve_safe_read_file, SchedulingErrorKind,
    SchedulingMcpLimits, SchedulingOutcomeKind, SchedulingToolError, SchedulingToolResponse,
    SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION,
};
use crate::desktop_introspection::{
    get_primavera_workflow_capability_matrix, query_runtime_primavera_capability,
};
use cemp_primavera::{
    apply_xer_patch_transactional, compare_schedule_roundtrip, compute_xer_bytes_sha256,
    preview_xer_patch, read_and_map_pmxml_bytes, read_and_map_xer_bytes, CapabilityActionKind,
    CompleteWorkflowCapabilityMatrix, HostRoundTripComparisonReport, HostRoundTripPhase,
    PmxmlReadOptions, PmxmlSecurityLimits, PrimaveraTargetDeployment, WorkflowCapabilityEntry,
    WorkflowCapabilityFamily, XerPatchApplyResult, XerPatchPlan, XerPatchPreviewReport,
    XerReadOptions,
};
use cemp_project::manifest::resolve_safe_workspace_path;
use cemp_project::{write_file_atomically, SignedApprovalToken, DEFAULT_APPROVAL_TTL_SECONDS};
use cemp_schedule::{
    apply_bulk_authoring, apply_global_change, apply_progress_updates, assign_named_baseline,
    build_portfolio_read_model, compute_baseline_variance_report, compute_earned_value,
    copy_wbs_subtree, create_project_from_template, evaluate_portfolio_thresholds,
    generate_headless_schedule_report, level_resources_local, preview_bulk_authoring,
    preview_global_change, preview_p6_xlsx_lane, preview_progress_updates,
    register_schedule_snapshot, run_schedule_health_audit, three_way_merge_reflection,
    ApprovedProgressException, AuthoringModelState, BaselineAssignment, BaselineVarianceReport,
    BulkAuthoringOp, BulkAuthoringPreview, CrossProjectLink, EarnedValueActivityInput,
    EarnedValuePolicy, EpsNode, GlobalChangePreview, GlobalChangeRule, HeadlessReportArtifact,
    HeadlessReportSelection, IssueRegisterEntry, LevelingActivityInput, LevelingResourceCapacity,
    LocalLevelingResult, ObsNode, P6XlsxLanePreview, P6XlsxSubjectArea, PortfolioProjectEntry,
    PortfolioReadModel, ProgressUpdateApplied, ProgressUpdatePolicy, ProgressUpdatePreview,
    ProgressUpdateRecord, ProjectEarnedValueReport, ReflectionMergeResult,
    SanitizedProjectTemplate, ScheduleDateTime, ScheduleHealthConfig, ScheduleHealthReport,
    ScheduleModel, ScheduleSnapshotRecord, ThresholdDefinition, WbsCopyOutcome,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

const CONTROLS_APPROVAL_DOMAIN: &str = "cemp.schedule.controls.apply.v1";
const AUTHOR_APPROVAL_DOMAIN: &str = "cemp.schedule.author.apply.v1";

fn sched_err(
    kind: SchedulingErrorKind,
    code: impl Into<String>,
    message: impl Into<String>,
) -> SchedulingToolError {
    SchedulingToolError::new(kind, code, message)
}

fn hash_json_sha256<T: Serialize>(value: &T) -> Result<String, SchedulingToolError> {
    let bytes = serde_json::to_vec(value).map_err(|e| {
        sched_err(
            SchedulingErrorKind::InternalServerError,
            "SERIALIZATION_ERROR",
            e.to_string(),
        )
    })?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

// ---------------------------------------------------------------------------
// 1. XER Patch Preview & Apply (P6-H3)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerPatchPreviewParams {
    pub source_xer_file: String,
    pub plan: XerPatchPlan,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

pub fn handle_xer_patch_preview(
    workspace: &Path,
    params: &XerPatchPreviewParams,
) -> Result<XerPatchPreviewReport, SchedulingToolError> {
    preview_xer_patch(workspace, &params.source_xer_file, &params.plan)
        .map_err(|e| sched_err(SchedulingErrorKind::InvalidRequest, e.code, e.message))
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerPatchApplyParams {
    pub source_xer_file: String,
    pub expected_original_xer_sha256: String,
    pub approved: bool,
    pub approval_token: String,
    pub plan: XerPatchPlan,
    #[serde(default)]
    pub simulate_fail_after_write: bool,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

pub fn handle_xer_patch_apply(
    workspace: &Path,
    params: &XerPatchApplyParams,
) -> Result<XerPatchApplyResult, SchedulingToolError> {
    if !params.approved {
        return Err(sched_err(
            SchedulingErrorKind::HumanReviewRequired,
            "APPROVAL_REQUIRED",
            "Explicit approval (approved=true) is required before publishing patched XER.",
        ));
    }
    apply_xer_patch_transactional(
        workspace,
        &params.source_xer_file,
        &params.expected_original_xer_sha256,
        &params.approval_token,
        &params.plan,
        params.simulate_fail_after_write,
    )
    .map_err(|e| sched_err(SchedulingErrorKind::StaleApproval, e.code, e.message))
}

// ---------------------------------------------------------------------------
// 2. Resource Leveling (P6-H10)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourceLevelingParams {
    pub activities: Vec<LevelingActivityInput>,
    pub capacities: Vec<LevelingResourceCapacity>,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

pub fn handle_resource_leveling(
    params: &ResourceLevelingParams,
) -> Result<LocalLevelingResult, SchedulingToolError> {
    level_resources_local(&params.activities, &params.capacities).map_err(|e| {
        sched_err(
            SchedulingErrorKind::InvalidSchedule,
            "RESOURCE_LEVELING_ERROR",
            e.to_string(),
        )
    })
}

// ---------------------------------------------------------------------------
// 3. Earned Value (P6-H10)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarnedValueParams {
    pub policy: EarnedValuePolicy,
    pub inputs: Vec<EarnedValueActivityInput>,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

pub fn handle_earned_value(
    params: &EarnedValueParams,
) -> Result<ProjectEarnedValueReport, SchedulingToolError> {
    compute_earned_value(&params.policy, &params.inputs).map_err(|e| {
        sched_err(
            SchedulingErrorKind::CostCalculationFailure,
            "EARNED_VALUE_ERROR",
            e.to_string(),
        )
    })
}

// ---------------------------------------------------------------------------
// 4. P6-H5 Recurring Controls: Baseline, Progress Preview/Apply, Health, Variance
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ControlsPreviewParams {
    pub current_snapshot: ScheduleSnapshotRecord,
    #[serde(default)]
    pub baseline_snapshot: Option<ScheduleSnapshotRecord>,
    #[serde(default)]
    pub baseline_assignment: Option<BaselineAssignment>,
    #[serde(default)]
    pub new_data_date: Option<ScheduleDateTime>,
    #[serde(default)]
    pub progress_updates: Vec<ProgressUpdateRecord>,
    #[serde(default)]
    pub policy: ProgressUpdatePolicy,
    #[serde(default)]
    pub approved_exceptions: Vec<ApprovedProgressException>,
    #[serde(default)]
    pub health_config: ScheduleHealthConfig,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ControlsPreviewReport {
    pub current_snapshot_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_assignment: Option<BaselineAssignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress_preview: Option<ProgressUpdatePreview>,
    pub health_report: ScheduleHealthReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variance_report: Option<BaselineVarianceReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_token: Option<String>,
    pub plan_hash: String,
}

pub fn handle_controls_preview(
    params: &ControlsPreviewParams,
) -> Result<ControlsPreviewReport, SchedulingToolError> {
    let rehashed_current = register_schedule_snapshot(
        params.current_snapshot.snapshot_id.clone(),
        params.current_snapshot.role,
        params.current_snapshot.revision,
        params.current_snapshot.project.clone(),
        params.current_snapshot.activities.clone(),
        params.current_snapshot.dependencies.clone(),
        params.current_snapshot.constraints.clone(),
        params.current_snapshot.calculation_result.clone(),
    )
    .map_err(|e| {
        sched_err(
            SchedulingErrorKind::InvalidSchedule,
            "SNAPSHOT_ERROR",
            e.to_string(),
        )
    })?;

    let baseline_assignment = match (&params.baseline_snapshot, &params.baseline_assignment) {
        (_, Some(a)) => Some(a.clone()),
        (Some(bl), None) => Some(assign_named_baseline(
            format!("BL-{}", bl.snapshot_id),
            format!("Baseline {}", bl.project.name),
            bl,
            "2026-01-01T00:00:00Z",
            "Auto-assigned from baseline_snapshot",
        )),
        (None, None) => None,
    };

    let progress_preview = if let Some(dd) = &params.new_data_date {
        Some(
            preview_progress_updates(
                &rehashed_current,
                dd.clone(),
                &params.progress_updates,
                &params.policy,
                &params.approved_exceptions,
            )
            .map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidSchedule,
                    "PROGRESS_PREVIEW_ERROR",
                    e.to_string(),
                )
            })?,
        )
    } else {
        None
    };

    let health_report = run_schedule_health_audit(
        &rehashed_current,
        params.baseline_snapshot.as_ref(),
        &params.health_config,
    );

    let variance_report = match (&params.baseline_snapshot, &baseline_assignment) {
        (Some(bl), Some(ba)) => Some(compute_baseline_variance_report(
            bl,
            ba,
            &rehashed_current,
            &[],
            &params.approved_exceptions,
        )),
        _ => None,
    };

    let plan_hash = hash_json_sha256(&(
        &rehashed_current.snapshot_sha256,
        &params.new_data_date,
        &params.progress_updates,
    ))?;

    let approval_token = if progress_preview
        .as_ref()
        .is_some_and(|p| p.unapproved_blocking_count == 0)
    {
        Some(
            SignedApprovalToken::issue(
                CONTROLS_APPROVAL_DOMAIN,
                &plan_hash,
                Some(rehashed_current.project.project_id.as_str()),
                Some(rehashed_current.revision),
                DEFAULT_APPROVAL_TTL_SECONDS,
            )
            .map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InternalServerError,
                    "APPROVAL_TOKEN_FAILED",
                    e,
                )
            })?,
        )
    } else {
        None
    };

    Ok(ControlsPreviewReport {
        current_snapshot_sha256: rehashed_current.snapshot_sha256,
        baseline_assignment,
        progress_preview,
        health_report,
        variance_report,
        approval_token,
        plan_hash,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ControlsApplyParams {
    pub current_snapshot: ScheduleSnapshotRecord,
    pub new_data_date: ScheduleDateTime,
    pub progress_updates: Vec<ProgressUpdateRecord>,
    #[serde(default)]
    pub policy: ProgressUpdatePolicy,
    #[serde(default)]
    pub approved_exceptions: Vec<ApprovedProgressException>,
    pub next_snapshot_id: String,
    #[serde(default)]
    pub output_snapshot_file: Option<String>,
    pub approved: bool,
    pub approval_token: String,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ControlsApplyReport {
    pub applied: ProgressUpdateApplied,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_snapshot_file: Option<String>,
}

pub fn handle_controls_apply(
    workspace: &Path,
    params: &ControlsApplyParams,
) -> Result<ControlsApplyReport, SchedulingToolError> {
    if !params.approved {
        return Err(sched_err(
            SchedulingErrorKind::HumanReviewRequired,
            "APPROVAL_REQUIRED",
            "Explicit approval (approved=true) is required before applying progress updates.",
        ));
    }
    let rehashed_current = register_schedule_snapshot(
        params.current_snapshot.snapshot_id.clone(),
        params.current_snapshot.role,
        params.current_snapshot.revision,
        params.current_snapshot.project.clone(),
        params.current_snapshot.activities.clone(),
        params.current_snapshot.dependencies.clone(),
        params.current_snapshot.constraints.clone(),
        params.current_snapshot.calculation_result.clone(),
    )
    .map_err(|e| {
        sched_err(
            SchedulingErrorKind::InvalidSchedule,
            "SNAPSHOT_ERROR",
            e.to_string(),
        )
    })?;

    let plan_hash = hash_json_sha256(&(
        &rehashed_current.snapshot_sha256,
        &Some(params.new_data_date.clone()),
        &params.progress_updates,
    ))?;

    SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.approval_token,
        CONTROLS_APPROVAL_DOMAIN,
        &plan_hash,
        Some(rehashed_current.project.project_id.as_str()),
        Some(rehashed_current.revision),
    )
    .map_err(|e| {
        sched_err(
            SchedulingErrorKind::StaleApproval,
            "INVALID_OR_STALE_APPROVAL_TOKEN",
            e,
        )
    })?;

    let preview = preview_progress_updates(
        &rehashed_current,
        params.new_data_date.clone(),
        &params.progress_updates,
        &params.policy,
        &params.approved_exceptions,
    )
    .map_err(|e| {
        sched_err(
            SchedulingErrorKind::InvalidSchedule,
            "PROGRESS_PREVIEW_ERROR",
            e.to_string(),
        )
    })?;

    let applied = apply_progress_updates(
        &rehashed_current,
        &preview,
        &params.progress_updates,
        &params.approved_exceptions,
        params.next_snapshot_id.clone(),
    )
    .map_err(|e| {
        sched_err(
            SchedulingErrorKind::InvalidSchedule,
            "PROGRESS_APPLY_ERROR",
            e.to_string(),
        )
    })?;

    let written_snapshot_file = if let Some(rel) = &params.output_snapshot_file {
        let safe = resolve_safe_workspace_path(workspace, rel).map_err(|e| {
            sched_err(
                SchedulingErrorKind::WorkspaceBoundaryViolation,
                "INVALID_OUTPUT_PATH",
                e.to_string(),
            )
        })?;
        let bytes = serde_json::to_vec_pretty(&applied.updated_snapshot).map_err(|e| {
            sched_err(
                SchedulingErrorKind::InternalServerError,
                "SERIALIZATION_ERROR",
                e.to_string(),
            )
        })?;
        write_file_atomically(&safe, &bytes).map_err(|e| {
            sched_err(
                SchedulingErrorKind::ExportWriteFailure,
                "ATOMIC_WRITE_FAILED",
                e.to_string(),
            )
        })?;
        Some(rel.clone())
    } else {
        None
    };

    Ok(ControlsApplyReport {
        applied,
        written_snapshot_file,
    })
}

// ---------------------------------------------------------------------------
// 5. P6-H9 Authoring, Bulk Change, Global Change, Reflection Merge, XLSX Lane
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum AuthoringOperationRequest {
    CreateFromTemplate {
        new_project_id: String,
        project_code: String,
        project_name: String,
        project_start: Option<ScheduleDateTime>,
        template: SanitizedProjectTemplate,
    },
    CopyWbsSubtree {
        state: AuthoringModelState,
        source_wbs_id: String,
        target_parent_wbs_id: Option<String>,
        id_prefix: String,
    },
    BulkChange {
        state: AuthoringModelState,
        ops: Vec<BulkAuthoringOp>,
    },
    GlobalChange {
        state: AuthoringModelState,
        rule: GlobalChangeRule,
    },
    ThreeWayMergeReflection {
        base: Box<AuthoringModelState>,
        source: Box<AuthoringModelState>,
        proposed: Box<AuthoringModelState>,
    },
    PreviewP6XlsxLane {
        state: AuthoringModelState,
        subject_area: P6XlsxSubjectArea,
        headers: Vec<String>,
        rows: Vec<BTreeMap<String, String>>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AuthorPreviewParams {
    pub operation: AuthoringOperationRequest,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AuthorPreviewReport {
    pub plan_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_state: Option<AuthoringModelState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulk_preview: Option<BulkAuthoringPreview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global_preview: Option<GlobalChangePreview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_copy: Option<WbsCopyOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflection_merge: Option<ReflectionMergeResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xlsx_preview: Option<P6XlsxLanePreview>,
}

fn execute_authoring_op(
    op: &AuthoringOperationRequest,
) -> Result<(AuthoringModelState, AuthorPreviewReport), SchedulingToolError> {
    let plan_hash = hash_json_sha256(op)?;
    match op {
        AuthoringOperationRequest::CreateFromTemplate {
            new_project_id,
            project_code,
            project_name,
            project_start,
            template,
        } => {
            let state = create_project_from_template(
                new_project_id,
                project_code,
                project_name,
                project_start.clone(),
                template,
            )
            .map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidRequest,
                    "AUTHOR_TEMPLATE_ERROR",
                    e.to_string(),
                )
            })?;
            Ok((
                state.clone(),
                AuthorPreviewReport {
                    plan_hash,
                    approval_token: None,
                    preview_state: Some(state),
                    bulk_preview: None,
                    global_preview: None,
                    wbs_copy: None,
                    reflection_merge: None,
                    xlsx_preview: None,
                },
            ))
        }
        AuthoringOperationRequest::CopyWbsSubtree {
            state,
            source_wbs_id,
            target_parent_wbs_id,
            id_prefix,
        } => {
            let mut normalized = state.clone();
            normalized.recompute_hash().map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidSchedule,
                    "AUTHOR_HASH_ERROR",
                    e.to_string(),
                )
            })?;
            let outcome = copy_wbs_subtree(
                &normalized,
                source_wbs_id,
                target_parent_wbs_id.as_deref(),
                id_prefix,
            )
            .map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidRequest,
                    "AUTHOR_WBS_COPY_ERROR",
                    e.to_string(),
                )
            })?;
            let next = outcome.updated_state.clone();
            Ok((
                next,
                AuthorPreviewReport {
                    plan_hash,
                    approval_token: None,
                    preview_state: None,
                    bulk_preview: None,
                    global_preview: None,
                    wbs_copy: Some(outcome),
                    reflection_merge: None,
                    xlsx_preview: None,
                },
            ))
        }
        AuthoringOperationRequest::BulkChange { state, ops } => {
            let mut normalized = state.clone();
            normalized.recompute_hash().map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidSchedule,
                    "AUTHOR_HASH_ERROR",
                    e.to_string(),
                )
            })?;
            let preview = preview_bulk_authoring(&normalized, ops).map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidRequest,
                    "AUTHOR_BULK_ERROR",
                    e.to_string(),
                )
            })?;
            let next = apply_bulk_authoring(&normalized, &preview, ops).map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidRequest,
                    "AUTHOR_BULK_ERROR",
                    e.to_string(),
                )
            })?;
            Ok((
                next.clone(),
                AuthorPreviewReport {
                    plan_hash,
                    approval_token: None,
                    preview_state: Some(next),
                    bulk_preview: Some(preview),
                    global_preview: None,
                    wbs_copy: None,
                    reflection_merge: None,
                    xlsx_preview: None,
                },
            ))
        }
        AuthoringOperationRequest::GlobalChange { state, rule } => {
            let mut normalized = state.clone();
            normalized.recompute_hash().map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidSchedule,
                    "AUTHOR_HASH_ERROR",
                    e.to_string(),
                )
            })?;
            let preview = preview_global_change(&normalized, rule).map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidRequest,
                    "AUTHOR_GLOBAL_CHANGE_ERROR",
                    e.to_string(),
                )
            })?;
            let next = apply_global_change(&normalized, &preview, rule).map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidRequest,
                    "AUTHOR_GLOBAL_CHANGE_ERROR",
                    e.to_string(),
                )
            })?;
            Ok((
                next.clone(),
                AuthorPreviewReport {
                    plan_hash,
                    approval_token: None,
                    preview_state: Some(next),
                    bulk_preview: None,
                    global_preview: Some(preview),
                    wbs_copy: None,
                    reflection_merge: None,
                    xlsx_preview: None,
                },
            ))
        }
        AuthoringOperationRequest::ThreeWayMergeReflection {
            base,
            source,
            proposed,
        } => {
            let merged = three_way_merge_reflection(base, source, proposed).map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidRequest,
                    "AUTHOR_MERGE_ERROR",
                    e.to_string(),
                )
            })?;
            let next = merged.merged_state.clone();
            Ok((
                next,
                AuthorPreviewReport {
                    plan_hash,
                    approval_token: None,
                    preview_state: None,
                    bulk_preview: None,
                    global_preview: None,
                    wbs_copy: None,
                    reflection_merge: Some(merged),
                    xlsx_preview: None,
                },
            ))
        }
        AuthoringOperationRequest::PreviewP6XlsxLane {
            state,
            subject_area,
            headers,
            rows,
        } => {
            let xlsx_preview = preview_p6_xlsx_lane(state, *subject_area, headers, rows);
            Ok((
                state.clone(),
                AuthorPreviewReport {
                    plan_hash,
                    approval_token: None,
                    preview_state: None,
                    bulk_preview: None,
                    global_preview: None,
                    wbs_copy: None,
                    reflection_merge: None,
                    xlsx_preview: Some(xlsx_preview),
                },
            ))
        }
    }
}

pub fn handle_author_preview(
    params: &AuthorPreviewParams,
) -> Result<AuthorPreviewReport, SchedulingToolError> {
    let (state, mut report) = execute_authoring_op(&params.operation)?;
    let token = SignedApprovalToken::issue(
        AUTHOR_APPROVAL_DOMAIN,
        &report.plan_hash,
        Some(state.project.project_id.as_str()),
        Some(1),
        DEFAULT_APPROVAL_TTL_SECONDS,
    )
    .map_err(|e| {
        sched_err(
            SchedulingErrorKind::InternalServerError,
            "APPROVAL_TOKEN_FAILED",
            e,
        )
    })?;
    report.approval_token = Some(token);
    Ok(report)
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AuthorApplyParams {
    pub operation: AuthoringOperationRequest,
    #[serde(default)]
    pub output_state_file: Option<String>,
    pub approved: bool,
    pub approval_token: String,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AuthorApplyReport {
    pub state: AuthoringModelState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_state_file: Option<String>,
}

pub fn handle_author_apply(
    workspace: &Path,
    params: &AuthorApplyParams,
) -> Result<AuthorApplyReport, SchedulingToolError> {
    if !params.approved {
        return Err(sched_err(
            SchedulingErrorKind::HumanReviewRequired,
            "APPROVAL_REQUIRED",
            "Explicit approval (approved=true) is required before applying authoring changes.",
        ));
    }
    let (state, report) = execute_authoring_op(&params.operation)?;
    SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.approval_token,
        AUTHOR_APPROVAL_DOMAIN,
        &report.plan_hash,
        Some(state.project.project_id.as_str()),
        Some(1),
    )
    .map_err(|e| {
        sched_err(
            SchedulingErrorKind::StaleApproval,
            "INVALID_OR_STALE_APPROVAL_TOKEN",
            e,
        )
    })?;

    let written_state_file = if let Some(rel) = &params.output_state_file {
        let safe = resolve_safe_workspace_path(workspace, rel).map_err(|e| {
            sched_err(
                SchedulingErrorKind::WorkspaceBoundaryViolation,
                "INVALID_OUTPUT_PATH",
                e.to_string(),
            )
        })?;
        let bytes = serde_json::to_vec_pretty(&state).map_err(|e| {
            sched_err(
                SchedulingErrorKind::InternalServerError,
                "SERIALIZATION_ERROR",
                e.to_string(),
            )
        })?;
        write_file_atomically(&safe, &bytes).map_err(|e| {
            sched_err(
                SchedulingErrorKind::ExportWriteFailure,
                "ATOMIC_WRITE_FAILED",
                e.to_string(),
            )
        })?;
        Some(rel.clone())
    } else {
        None
    };

    Ok(AuthorApplyReport {
        state,
        written_state_file,
    })
}

// ---------------------------------------------------------------------------
// 6. P6-H11 Portfolio, Governance & Headless Reporting
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PortfolioReportParams {
    pub eps_nodes: Vec<EpsNode>,
    pub obs_nodes: Vec<ObsNode>,
    pub projects: Vec<PortfolioProjectEntry>,
    #[serde(default)]
    pub cross_project_links: Vec<CrossProjectLink>,
    #[serde(default)]
    pub thresholds: Vec<ThresholdDefinition>,
    #[serde(default)]
    pub schedule_model: Option<ScheduleModel>,
    #[serde(default)]
    pub report_selection: Option<HeadlessReportSelection>,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PortfolioReportOutput {
    pub portfolio: PortfolioReadModel,
    pub threshold_issues: Vec<IssueRegisterEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headless_report: Option<HeadlessReportArtifact>,
}

pub fn handle_portfolio_report(
    params: &PortfolioReportParams,
) -> Result<PortfolioReportOutput, SchedulingToolError> {
    let portfolio = build_portfolio_read_model(
        params.eps_nodes.clone(),
        params.obs_nodes.clone(),
        params.projects.clone(),
        params.cross_project_links.clone(),
    )
    .map_err(|e| {
        sched_err(
            SchedulingErrorKind::InvalidRequest,
            "PORTFOLIO_BUILD_ERROR",
            e.to_string(),
        )
    })?;

    let threshold_issues = evaluate_portfolio_thresholds(&portfolio, &params.thresholds);

    let headless_report = match (&params.schedule_model, &params.report_selection) {
        (Some(model), Some(sel)) => {
            Some(generate_headless_schedule_report(model, sel).map_err(|e| {
                sched_err(
                    SchedulingErrorKind::InvalidRequest,
                    "HEADLESS_REPORT_ERROR",
                    e.to_string(),
                )
            })?)
        }
        (None, Some(_)) => {
            return Err(sched_err(
                SchedulingErrorKind::InvalidRequest,
                "HEADLESS_REPORT_MISSING_MODEL",
                "schedule_model is required when report_selection is provided.",
            ));
        }
        _ => None,
    };

    Ok(PortfolioReportOutput {
        portfolio,
        threshold_issues,
        headless_report,
    })
}

// ---------------------------------------------------------------------------
// 7. P6-H12 Workflow Capability Matrix Discovery
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraCapabilityMatrixParams {
    #[serde(default)]
    pub family: Option<WorkflowCapabilityFamily>,
    #[serde(default)]
    pub deployment: Option<PrimaveraTargetDeployment>,
    #[serde(default)]
    pub action: Option<CapabilityActionKind>,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PrimaveraCapabilityMatrixOutput {
    pub matrix: CompleteWorkflowCapabilityMatrix,
    pub filtered_entries: Vec<WorkflowCapabilityEntry>,
}

pub fn handle_primavera_capability_matrix(
    params: &PrimaveraCapabilityMatrixParams,
) -> Result<PrimaveraCapabilityMatrixOutput, SchedulingToolError> {
    let matrix = get_primavera_workflow_capability_matrix();
    let filtered_entries =
        query_runtime_primavera_capability(params.family, params.deployment, params.action);
    Ok(PrimaveraCapabilityMatrixOutput {
        matrix,
        filtered_entries,
    })
}

pub fn encode_primavera_hardening_outcome<T: Serialize>(
    tool_name: &str,
    outcome: Result<T, SchedulingToolError>,
    limits: Option<&SchedulingMcpLimits>,
) -> Result<rmcp::model::CallToolResult, rmcp::ErrorData> {
    let max_out = limits
        .map(|l| l.max_output_bytes)
        .unwrap_or_else(|| SchedulingMcpLimits::default().max_output_bytes);
    let wrapped = outcome.map(|res| SchedulingToolResponse {
        schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
        success: true,
        operation: tool_name.to_string(),
        outcome: SchedulingOutcomeKind::Succeeded,
        error_kind: None,
        error_code: None,
        error_message: None,
        result: Some(res),
        diagnostics: Vec::new(),
        provenance: None,
        model_sha256: None,
        revision: None,
        warnings: Vec::new(),
    });
    encode_tool_outcome(tool_name, wrapped, max_out)
}

// ---------------------------------------------------------------------------
// 7. PR-13 Round-Trip Verification & P6 Professional Operator Handoff
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleRoundtripVerifyParams {
    /// Workspace-relative `.xer` or `.xml` (PMXML) baseline export generated by CEMP or source baseline.
    pub baseline_file: String,
    /// Optional workspace-relative `.xer` or `.xml` re-export produced by Primavera P6 Professional GUI.
    /// Omit to validate baseline readiness and retrieve step-by-step operator GUI handoff instructions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reexported_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_selected_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reexported_selected_project_id: Option<String>,
    /// Comparison phase (defaults to `after_schedule_parity`).
    #[serde(default)]
    pub phase: Option<HostRoundTripPhase>,
    #[serde(default)]
    pub limits: Option<SchedulingMcpLimits>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleRoundtripVerifyResult {
    /// File comparison only. Never infer native scheduling from tool success.
    #[serde(default)]
    pub exchange_parity: Option<bool>,
    #[serde(default)]
    pub native_scheduling_verified: bool,
    pub execution_mode: String,
    pub p6_installed: bool,
    pub status: String,
    pub baseline_file: String,
    pub baseline_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reexported_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reexported_sha256: Option<String>,
    pub phase: HostRoundTripPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<HostRoundTripComparisonReport>,
    pub operator_handoff_steps: Vec<String>,
}

fn load_schedule_model_from_exchange_file(
    workspace: &Path,
    rel_path: &str,
    selected_project_id: Option<String>,
    max_file_bytes: usize,
) -> Result<(String, ScheduleModel), SchedulingToolError> {
    let (norm, canon) = resolve_safe_read_file(workspace, rel_path)?;
    let bytes = read_bounded_workspace_bytes(&norm, &canon, max_file_bytes)?;
    let sha = compute_xer_bytes_sha256(&bytes);
    let lower = norm.to_ascii_lowercase();

    let model = if lower.ends_with(".xer") {
        let mapped = read_and_map_xer_bytes(
            &bytes,
            &XerReadOptions {
                selected_project_id,
                compute_cpm_after_import: false,
                ..Default::default()
            },
        )
        .map_err(|e| {
            sched_err(
                SchedulingErrorKind::InvalidRequest,
                "XER_READ_ERROR",
                e.to_string(),
            )
        })?;
        mapped.model
    } else if lower.ends_with(".xml") {
        let mapped = read_and_map_pmxml_bytes(
            &bytes,
            &PmxmlReadOptions {
                limits: PmxmlSecurityLimits {
                    max_file_bytes,
                    ..PmxmlSecurityLimits::default()
                },
                selected_project_id,
                compute_cpm_after_import: false,
                ..Default::default()
            },
        )
        .map_err(|e| {
            sched_err(
                SchedulingErrorKind::InvalidRequest,
                "PMXML_READ_ERROR",
                e.to_string(),
            )
        })?;
        mapped.model
    } else {
        return Err(sched_err(
            SchedulingErrorKind::InvalidRequest,
            "UNSUPPORTED_SCHEDULE_EXCHANGE_FORMAT",
            format!("Unsupported schedule exchange file '{norm}': expected .xer or .xml (PMXML)."),
        ));
    };

    Ok((sha, model))
}

pub fn handle_schedule_roundtrip_verify(
    workspace: &Path,
    params: &ScheduleRoundtripVerifyParams,
) -> Result<ScheduleRoundtripVerifyResult, SchedulingToolError> {
    let max_bytes = params
        .limits
        .as_ref()
        .map(|l| l.max_file_bytes)
        .unwrap_or_else(|| SchedulingMcpLimits::default().max_file_bytes);
    let phase = params
        .phase
        .unwrap_or(HostRoundTripPhase::AfterScheduleParity);

    let (baseline_sha256, baseline_model) = load_schedule_model_from_exchange_file(
        workspace,
        &params.baseline_file,
        params.baseline_selected_project_id.clone(),
        max_bytes,
    )?;

    let p6_installed =
        crate::tools::detect_system_info(&crate::tools::SystemEnvironment, workspace)
            .primavera_installed;
    let handoff_steps = vec![
        format!(
            "1. Open Primavera P6 Professional GUI and import '{}' using 'Create New Project' into an isolated EPS node (or an allowlisted Update Existing target).",
            params.baseline_file
        ),
        "2. Verify import log completes cleanly and inspect WBS, calendars, constraints, actuals, and resource costs.".to_string(),
        "3. Run Schedule (F9) in Primavera P6 Professional to compute authoritative vendor CPM dates and float.".to_string(),
        "4. Export the scheduled project back to workspace as XER (.xer) or PMXML (.xml) and re-run 'cemp_schedule_roundtrip_verify' with 'reexported_file' set.".to_string(),
    ];

    if let Some(ref reexp_rel) = params.reexported_file {
        let (reexp_sha, reexp_model) = load_schedule_model_from_exchange_file(
            workspace,
            reexp_rel,
            params.reexported_selected_project_id.clone(),
            max_bytes,
        )?;
        let report = compare_schedule_roundtrip(&baseline_model, &reexp_model, phase);
        let status = if report.passed {
            "RoundtripVerified"
        } else {
            "RoundtripDriftDetected"
        };
        Ok(ScheduleRoundtripVerifyResult {
            execution_mode: "operator_handoff".to_string(),
            p6_installed,
            status: status.to_string(),
            exchange_parity: Some(report.passed),
            native_scheduling_verified: false,
            baseline_file: params.baseline_file.clone(),
            baseline_sha256,
            reexported_file: Some(reexp_rel.clone()),
            reexported_sha256: Some(reexp_sha),
            phase,
            comparison: Some(report),
            operator_handoff_steps: handoff_steps,
        })
    } else {
        Ok(ScheduleRoundtripVerifyResult {
            execution_mode: "operator_handoff".to_string(),
            p6_installed,
            status: "AwaitingOperatorHandoff".to_string(),
            exchange_parity: None,
            native_scheduling_verified: false,
            baseline_file: params.baseline_file.clone(),
            baseline_sha256,
            reexported_file: None,
            reexported_sha256: None,
            phase,
            comparison: None,
            operator_handoff_steps: handoff_steps,
        })
    }
}
