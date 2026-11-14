//! MCP handlers for `simulate_what_if_scenario` and `compare_schedules`.

use super::build_and_validate::{
    map_cost_error, summarize_cost_output, summarize_cpm_output, CostSummaryView, CpmSummaryView,
};
use super::{
    build_provenance_summary, enforce_request_bounds, map_cpm_error, resolve_schedule_model_input,
    SchedulingDiagnostic, SchedulingErrorKind, SchedulingMcpLimits, SchedulingOutcomeKind,
    SchedulingToolError, SchedulingToolResponse, SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION,
};
use cemp_schedule::{
    ActivityId, ActivityStatus, CalendarId, ConstraintId, CostAmount, CostCalculationOutput,
    CostEngine, CostEngineConfig, CurrencyCode, Dependency, DependencyId, ExactDecimal,
    LagCalendarBasis, PercentComplete, RelationshipType, ResourceAssignmentId, ResourceId,
    ScheduleAuthorityStatus, ScheduleCalculationOutput, ScheduleConstraint, ScheduleDuration,
    ScheduleEngine, ScheduleModel, SignedDuration, TimestampUtc,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const fn default_true() -> bool {
    true
}

/// Typed, bounded change operations applicable in memory during `simulate_what_if_scenario`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "change_type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScenarioChange {
    ModifyActivityDuration {
        activity_id: ActivityId,
        new_original_duration_seconds: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_remaining_duration_seconds: Option<i64>,
    },
    ModifyActivityStatus {
        activity_id: ActivityId,
        status: ActivityStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        percent_complete: Option<ExactDecimal>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actual_duration_seconds: Option<i64>,
    },
    AssignActivityCalendar {
        activity_id: ActivityId,
        calendar_id: Option<CalendarId>,
    },
    AddDependency {
        dependency: Dependency,
    },
    RemoveDependency {
        dependency_id: DependencyId,
    },
    ModifyDependency {
        dependency_id: DependencyId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relationship_type: Option<RelationshipType>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lag_seconds: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lag_calendar_basis: Option<LagCalendarBasis>,
    },
    AddOrReplaceConstraint {
        constraint: ScheduleConstraint,
    },
    RemoveConstraint {
        constraint_id: ConstraintId,
    },
    ModifyActivityBudgetCost {
        activity_id: ActivityId,
        budgeted_cost: CostAmount,
    },
    ModifyResourceUnitCost {
        resource_id: ResourceId,
        unit_cost: CostAmount,
    },
    ModifyAssignmentQuantities {
        resource_assignment_id: ResourceAssignmentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        planned_quantity: Option<ExactDecimal>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actual_quantity: Option<ExactDecimal>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remaining_quantity: Option<ExactDecimal>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        planned_cost: Option<CostAmount>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actual_cost: Option<CostAmount>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remaining_cost: Option<CostAmount>,
    },
}

/// Input parameters for `simulate_what_if_scenario`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SimulateWhatIfScenarioParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_model: Option<ScheduleModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_model_file: Option<String>,
    /// Ordered list of typed what-if changes applied strictly to an isolated clone.
    pub changes: Vec<ScenarioChange>,
    /// Optional human-readable scenario label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_name: Option<String>,
    /// Also recalculate M7.3 costs and cash-flow delta across baseline vs scenario (default `true`).
    #[serde(default = "default_true")]
    pub compute_cost_delta: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_config: Option<CostEngineConfig>,
    /// Include the modified scenario `ScheduleModel` (never human-approved, Draft status) in output (default `false`).
    #[serde(default)]
    pub include_scenario_model: bool,
    /// Optional deterministic calculation timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculation_timestamp: Option<TimestampUtc>,
    /// Optional security/resource bounds override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SchedulingMcpLimits>,
}

/// Per-activity CPM impact observed between baseline and scenario (or two schedules).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivityCpmDelta {
    pub activity_id: ActivityId,
    pub baseline_early_start_ticks: i64,
    pub target_early_start_ticks: i64,
    pub early_start_delta_ticks: i64,
    pub baseline_early_finish_ticks: i64,
    pub target_early_finish_ticks: i64,
    pub early_finish_delta_ticks: i64,
    pub baseline_total_float_ticks: i64,
    pub target_total_float_ticks: i64,
    pub total_float_delta_ticks: i64,
    pub baseline_is_critical: bool,
    pub target_is_critical: bool,
}

/// Currency-safe cost delta explicitly preserving `Unknown` vs known zero (`0`) semantics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurrencyPlannedCostDelta {
    pub currency: CurrencyCode,
    pub baseline_planned: ExactDecimal,
    pub target_planned: ExactDecimal,
    /// `target_planned - baseline_planned` when both sides are complete for this currency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_planned: Option<ExactDecimal>,
    pub baseline_complete: bool,
    pub target_complete: bool,
}

/// High-level schedule impact comparison block shared by `simulate_what_if_scenario` and `compare_schedules`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CpmComparisonDelta {
    pub baseline_project_start_ticks: i64,
    pub target_project_start_ticks: i64,
    pub baseline_project_finish_ticks: i64,
    pub target_project_finish_ticks: i64,
    pub project_finish_delta_ticks: i64,
    pub baseline_total_duration_ticks: i64,
    pub target_total_duration_ticks: i64,
    pub project_duration_delta_ticks: i64,
    pub newly_critical_activity_ids: Vec<ActivityId>,
    pub no_longer_critical_activity_ids: Vec<ActivityId>,
    pub changed_activity_deltas: Vec<ActivityCpmDelta>,
    pub changed_activity_deltas_truncated: bool,
}

/// High-level financial delta block preserving unknown counts separately from zero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostComparisonDelta {
    pub baseline_unknown_planned_items: usize,
    pub target_unknown_planned_items: usize,
    pub baseline_planned_complete: bool,
    pub target_planned_complete: bool,
    pub planned_by_currency_deltas: Vec<CurrencyPlannedCostDelta>,
}

/// Structured output returned by `simulate_what_if_scenario`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SimulateWhatIfScenarioData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_name: Option<String>,
    pub applied_change_count: usize,
    pub baseline_model_sha256: String,
    pub scenario_model_sha256: String,
    pub baseline_cpm: CpmSummaryView,
    pub scenario_cpm: CpmSummaryView,
    pub cpm_delta: CpmComparisonDelta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_cost: Option<CostSummaryView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_cost: Option<CostSummaryView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_delta: Option<CostComparisonDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_model: Option<ScheduleModel>,
    pub scenario_engineering_checked: bool,
}

/// Input parameters for `compare_schedules`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompareSchedulesParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_model: Option<ScheduleModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_model_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_model: Option<ScheduleModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_model_file: Option<String>,
    /// Compute deterministic M7.2 CPM on both schedules and include date/float/critical-path diff (default `true`).
    #[serde(default = "default_true")]
    pub compute_cpm_comparison: bool,
    /// Compute deterministic M7.3 budget comparison preserving Unknown vs Zero (default `false`).
    #[serde(default)]
    pub compute_cost_comparison: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_config: Option<CostEngineConfig>,
    /// Optional security/resource bounds override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SchedulingMcpLimits>,
}

/// Deterministic modification entry for one activity matched by `ActivityId`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModifiedActivityDiff {
    pub activity_id: ActivityId,
    pub baseline_code: String,
    pub target_code: String,
    pub changed_fields: Vec<String>,
}

/// Entity-level deterministic diff summary across baseline and target models.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructuralScheduleDiff {
    pub models_canonically_identical: bool,
    pub added_wbs_ids: Vec<String>,
    pub removed_wbs_ids: Vec<String>,
    pub added_activity_ids: Vec<ActivityId>,
    pub removed_activity_ids: Vec<ActivityId>,
    pub modified_activities: Vec<ModifiedActivityDiff>,
    pub added_dependency_ids: Vec<DependencyId>,
    pub removed_dependency_ids: Vec<DependencyId>,
    pub modified_dependency_ids: Vec<DependencyId>,
    pub added_constraint_ids: Vec<ConstraintId>,
    pub removed_constraint_ids: Vec<ConstraintId>,
    pub modified_constraint_ids: Vec<ConstraintId>,
    pub diff_lists_truncated: bool,
}

/// Structured output returned by `compare_schedules`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompareSchedulesData {
    pub baseline_project_id: String,
    pub target_project_id: String,
    pub baseline_revision: u64,
    pub target_revision: u64,
    pub baseline_model_sha256: String,
    pub target_model_sha256: String,
    pub structural_diff: StructuralScheduleDiff,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpm_delta: Option<CpmComparisonDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_delta: Option<CostComparisonDelta>,
}

pub fn handle_simulate_what_if_scenario(
    workspace: &Path,
    params: &SimulateWhatIfScenarioParams,
) -> Result<SchedulingToolResponse<SimulateWhatIfScenarioData>, SchedulingToolError> {
    let limits = params.limits.clone().unwrap_or_default();
    enforce_request_bounds(params, &limits)?;

    if params.changes.len() > limits.max_scenario_changes {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::ResourceLimitExceeded,
            "SCENARIO_CHANGES_LIMIT_EXCEEDED",
            format!(
                "Scenario change count ({}) exceeds limits.max_scenario_changes ({})",
                params.changes.len(),
                limits.max_scenario_changes
            ),
        ));
    }

    let (baseline, baseline_source) = resolve_schedule_model_input(
        workspace,
        params.baseline_model.as_ref(),
        params.baseline_model_file.as_deref(),
        "baseline_model",
        &limits,
    )?;

    let baseline_sha256 = baseline.canonical_sha256().map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "BASELINE_HASH_FAILED",
            e.to_string(),
        )
    })?;

    // Baseline calculation on clean original clone.
    let cpm_cfg = cemp_schedule::CpmConfig {
        calculation_timestamp: params.calculation_timestamp,
        ..Default::default()
    };
    let baseline_cpm_out =
        ScheduleEngine::calculate_with_config(&baseline, &cpm_cfg).map_err(map_cpm_error)?;

    // Isolate what-if modifications on an independent clone with reset draft authority.
    let mut scenario = baseline.clone();
    scenario.calculation_results = None;
    scenario.authority_status = ScheduleAuthorityStatus::Draft;
    scenario.revision.schedule_revision = baseline.revision.schedule_revision.saturating_add(1);
    scenario.revision.model_sha256 = None;

    for (idx, change) in params.changes.iter().enumerate() {
        apply_scenario_change(&mut scenario, change, idx)?;
    }

    let scenario_sha256 = scenario.canonical_sha256().map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "SCENARIO_HASH_FAILED",
            e.to_string(),
        )
    })?;

    let scenario_cpm_out =
        ScheduleEngine::calculate_with_config(&scenario, &cpm_cfg).map_err(map_cpm_error)?;

    let cpm_delta = compute_cpm_delta(
        &baseline_cpm_out,
        &scenario_cpm_out,
        limits.max_detail_items,
    );

    let (baseline_cost_view, scenario_cost_view, cost_delta) = if params.compute_cost_delta {
        let mut cost_cfg = params.cost_config.clone().unwrap_or_default();
        cost_cfg.cpm = cpm_cfg.clone();
        if params.calculation_timestamp.is_some() {
            cost_cfg.calculated_at = params.calculation_timestamp;
        }
        let b_cost = CostEngine::calculate_with_cpm(&baseline, &baseline_cpm_out.result, &cost_cfg)
            .map_err(map_cost_error)?;
        let s_cost = CostEngine::calculate_with_cpm(&scenario, &scenario_cpm_out.result, &cost_cfg)
            .map_err(map_cost_error)?;
        let delta = compute_cost_delta(&b_cost, &s_cost)?;
        (
            Some(summarize_cost_output(&b_cost, true)),
            Some(summarize_cost_output(&s_cost, true)),
            Some(delta),
        )
    } else {
        (None, None, None)
    };

    let mut warnings = Vec::new();
    warnings.extend(scenario_cpm_out.result.metadata.warnings.clone());
    let mut diagnostics = Vec::new();
    if cpm_delta.project_finish_delta_ticks > 0 {
        diagnostics.push(SchedulingDiagnostic {
            severity: "warning".to_string(),
            code: "SCENARIO_FINISH_SLIPPED".to_string(),
            entity_type: Some("project".to_string()),
            entity_id: Some(scenario.project.project_id.as_str().to_string()),
            field: Some("calculated_project_finish".to_string()),
            message: format!(
                "Scenario extends calculated project finish by {} seconds.",
                cpm_delta.project_finish_delta_ticks
            ),
        });
    }

    let provenance = build_provenance_summary(
        &scenario,
        Some(scenario_sha256.clone()),
        Some(scenario_cpm_out.canonical_result_sha256.clone()),
        scenario_cost_view
            .as_ref()
            .map(|c| c.canonical_cost_result_sha256.clone()),
        baseline_source.map(|(r, _)| r),
        None,
        "Non-destructive in-memory what-if simulation; baseline model and workspace files remain completely untouched.",
    );

    Ok(SchedulingToolResponse {
        schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
        success: true,
        operation: "simulate_what_if_scenario".to_string(),
        outcome: if warnings.is_empty() {
            SchedulingOutcomeKind::Succeeded
        } else {
            SchedulingOutcomeKind::SucceededWithWarnings
        },
        error_kind: None,
        error_code: None,
        error_message: None,
        result: Some(SimulateWhatIfScenarioData {
            scenario_name: params.scenario_name.clone(),
            applied_change_count: params.changes.len(),
            baseline_model_sha256: baseline_sha256,
            scenario_model_sha256: scenario_sha256.clone(),
            baseline_cpm: summarize_cpm_output(
                &baseline,
                &baseline_cpm_out,
                true,
                limits.max_detail_items,
            ),
            scenario_cpm: summarize_cpm_output(
                &scenario,
                &scenario_cpm_out,
                true,
                limits.max_detail_items,
            ),
            cpm_delta,
            baseline_cost: baseline_cost_view,
            scenario_cost: scenario_cost_view,
            cost_delta,
            scenario_model: if params.include_scenario_model {
                Some(scenario.clone())
            } else {
                None
            },
            scenario_engineering_checked: false,
        }),
        diagnostics,
        provenance: Some(provenance),
        model_sha256: Some(scenario_sha256),
        revision: Some(scenario.revision.schedule_revision),
        warnings,
    })
}

pub fn handle_compare_schedules(
    workspace: &Path,
    params: &CompareSchedulesParams,
) -> Result<SchedulingToolResponse<CompareSchedulesData>, SchedulingToolError> {
    let limits = params.limits.clone().unwrap_or_default();
    enforce_request_bounds(params, &limits)?;

    let (baseline, baseline_src) = resolve_schedule_model_input(
        workspace,
        params.baseline_model.as_ref(),
        params.baseline_model_file.as_deref(),
        "baseline_model",
        &limits,
    )?;
    let (target, _) = resolve_schedule_model_input(
        workspace,
        params.target_model.as_ref(),
        params.target_model_file.as_deref(),
        "target_model",
        &limits,
    )?;

    let baseline_sha256 = baseline.canonical_sha256().map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "BASELINE_HASH_FAILED",
            e.to_string(),
        )
    })?;
    let target_sha256 = target.canonical_sha256().map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "TARGET_HASH_FAILED",
            e.to_string(),
        )
    })?;

    let structural_diff = compute_structural_diff(
        &baseline,
        &target,
        &baseline_sha256,
        &target_sha256,
        limits.max_detail_items,
    );

    let (cpm_delta, b_cpm_opt, t_cpm_opt) = if params.compute_cpm_comparison {
        let b_out = ScheduleEngine::calculate(&baseline).map_err(map_cpm_error)?;
        let t_out = ScheduleEngine::calculate(&target).map_err(map_cpm_error)?;
        let delta = compute_cpm_delta(&b_out, &t_out, limits.max_detail_items);
        (Some(delta), Some(b_out), Some(t_out))
    } else {
        (None, None, None)
    };

    let cost_delta = if params.compute_cost_comparison {
        let cost_cfg = params.cost_config.clone().unwrap_or_default();
        let b_cost = if let Some(ref b_cpm) = b_cpm_opt {
            CostEngine::calculate_with_cpm(&baseline, &b_cpm.result, &cost_cfg)
        } else {
            CostEngine::calculate_with_config(&baseline, &cost_cfg)
        }
        .map_err(map_cost_error)?;
        let t_cost = if let Some(ref t_cpm) = t_cpm_opt {
            CostEngine::calculate_with_cpm(&target, &t_cpm.result, &cost_cfg)
        } else {
            CostEngine::calculate_with_config(&target, &cost_cfg)
        }
        .map_err(map_cost_error)?;
        Some(compute_cost_delta(&b_cost, &t_cost)?)
    } else {
        None
    };

    let mut warnings = Vec::new();
    if baseline.project.project_id != target.project.project_id {
        warnings.push(format!(
            "[PROJECT_ID_MISMATCH] Comparing baseline '{}' against target '{}' with distinct project_id values.",
            baseline.project.project_id.as_str(),
            target.project.project_id.as_str()
        ));
    }

    let provenance = build_provenance_summary(
        &target,
        Some(target_sha256.clone()),
        t_cpm_opt.map(|c| c.canonical_result_sha256),
        None,
        baseline_src.map(|(r, _)| r),
        None,
        "Read-only deterministic entity/CPM/cost schedule comparison using stable canonical IDs.",
    );

    Ok(SchedulingToolResponse {
        schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
        success: true,
        operation: "compare_schedules".to_string(),
        outcome: if warnings.is_empty() {
            SchedulingOutcomeKind::Succeeded
        } else {
            SchedulingOutcomeKind::SucceededWithWarnings
        },
        error_kind: None,
        error_code: None,
        error_message: None,
        result: Some(CompareSchedulesData {
            baseline_project_id: baseline.project.project_id.as_str().to_string(),
            target_project_id: target.project.project_id.as_str().to_string(),
            baseline_revision: baseline.revision.schedule_revision,
            target_revision: target.revision.schedule_revision,
            baseline_model_sha256: baseline_sha256,
            target_model_sha256: target_sha256.clone(),
            structural_diff,
            cpm_delta,
            cost_delta,
        }),
        diagnostics: Vec::new(),
        provenance: Some(provenance),
        model_sha256: Some(target_sha256),
        revision: Some(target.revision.schedule_revision),
        warnings,
    })
}

fn apply_scenario_change(
    model: &mut ScheduleModel,
    change: &ScenarioChange,
    idx: usize,
) -> Result<(), SchedulingToolError> {
    match change {
        ScenarioChange::ModifyActivityDuration {
            activity_id,
            new_original_duration_seconds,
            new_remaining_duration_seconds,
        } => {
            let act = model
                .activities
                .iter_mut()
                .find(|a| &a.activity_id == activity_id)
                .ok_or_else(|| unknown_entity_error(idx, "activity", activity_id.as_str()))?;
            act.original_duration = ScheduleDuration::from_seconds(*new_original_duration_seconds)
                .map_err(|e| {
                    SchedulingToolError::new(
                        SchedulingErrorKind::InvalidRequest,
                        "INVALID_DURATION_CHANGE",
                        format!("Change #{idx}: {e}"),
                    )
                })?;
            if let Some(rem) = new_remaining_duration_seconds {
                let d = ScheduleDuration::from_seconds(*rem).map_err(|e| {
                    SchedulingToolError::new(
                        SchedulingErrorKind::InvalidRequest,
                        "INVALID_REMAINING_DURATION_CHANGE",
                        format!("Change #{idx}: {e}"),
                    )
                })?;
                act.remaining_duration = Some(d);
            }
        }
        ScenarioChange::ModifyActivityStatus {
            activity_id,
            status,
            percent_complete,
            actual_duration_seconds,
        } => {
            let act = model
                .activities
                .iter_mut()
                .find(|a| &a.activity_id == activity_id)
                .ok_or_else(|| unknown_entity_error(idx, "activity", activity_id.as_str()))?;
            act.status = *status;
            if let Some(pct) = percent_complete {
                let pc = PercentComplete(*pct);
                if !pc.is_within_bounds() {
                    return Err(SchedulingToolError::new(
                        SchedulingErrorKind::InvalidRequest,
                        "INVALID_PERCENT_COMPLETE",
                        format!("Change #{idx}: percent_complete {pct} outside [0, 100]"),
                    ));
                }
                act.percent_complete = Some(pc);
            }
            if let Some(secs) = actual_duration_seconds {
                let d = ScheduleDuration::from_seconds(*secs).map_err(|e| {
                    SchedulingToolError::new(
                        SchedulingErrorKind::InvalidRequest,
                        "INVALID_ACTUAL_DURATION",
                        format!("Change #{idx}: {e}"),
                    )
                })?;
                act.actual_duration = Some(d);
            }
        }
        ScenarioChange::AssignActivityCalendar {
            activity_id,
            calendar_id,
        } => {
            if let Some(ref cid) = calendar_id {
                if !model.calendars.iter().any(|c| &c.calendar_id == cid) {
                    return Err(unknown_entity_error(idx, "calendar", cid.as_str()));
                }
            }
            let act = model
                .activities
                .iter_mut()
                .find(|a| &a.activity_id == activity_id)
                .ok_or_else(|| unknown_entity_error(idx, "activity", activity_id.as_str()))?;
            act.calendar_id = calendar_id.clone();
        }
        ScenarioChange::AddDependency { dependency } => {
            if model
                .dependencies
                .iter()
                .any(|d| d.dependency_id == dependency.dependency_id)
            {
                return Err(SchedulingToolError::new(
                    SchedulingErrorKind::InvalidRequest,
                    "DUPLICATE_DEPENDENCY_ID",
                    format!(
                        "Change #{idx}: dependency '{}' already exists",
                        dependency.dependency_id.as_str()
                    ),
                ));
            }
            model.dependencies.push(dependency.clone());
        }
        ScenarioChange::RemoveDependency { dependency_id } => {
            let before = model.dependencies.len();
            model
                .dependencies
                .retain(|d| &d.dependency_id != dependency_id);
            if model.dependencies.len() == before {
                return Err(unknown_entity_error(
                    idx,
                    "dependency",
                    dependency_id.as_str(),
                ));
            }
        }
        ScenarioChange::ModifyDependency {
            dependency_id,
            relationship_type,
            lag_seconds,
            lag_calendar_basis,
        } => {
            let dep = model
                .dependencies
                .iter_mut()
                .find(|d| &d.dependency_id == dependency_id)
                .ok_or_else(|| unknown_entity_error(idx, "dependency", dependency_id.as_str()))?;
            if let Some(rt) = relationship_type {
                dep.relationship_type = *rt;
            }
            if let Some(lag) = lag_seconds {
                dep.lag = SignedDuration::from_seconds(*lag);
            }
            if let Some(basis) = lag_calendar_basis {
                dep.lag_calendar_basis = basis.clone();
            }
        }
        ScenarioChange::AddOrReplaceConstraint { constraint } => {
            if let Some(existing) = model
                .constraints
                .iter_mut()
                .find(|c| c.constraint_id == constraint.constraint_id)
            {
                *existing = constraint.clone();
            } else {
                model.constraints.push(constraint.clone());
            }
        }
        ScenarioChange::RemoveConstraint { constraint_id } => {
            let before = model.constraints.len();
            model
                .constraints
                .retain(|c| &c.constraint_id != constraint_id);
            if model.constraints.len() == before {
                return Err(unknown_entity_error(
                    idx,
                    "constraint",
                    constraint_id.as_str(),
                ));
            }
        }
        ScenarioChange::ModifyActivityBudgetCost {
            activity_id,
            budgeted_cost,
        } => {
            let act = model
                .activities
                .iter_mut()
                .find(|a| &a.activity_id == activity_id)
                .ok_or_else(|| unknown_entity_error(idx, "activity", activity_id.as_str()))?;
            act.budgeted_cost = budgeted_cost.clone();
        }
        ScenarioChange::ModifyResourceUnitCost {
            resource_id,
            unit_cost,
        } => {
            let res = model
                .resources
                .iter_mut()
                .find(|r| &r.resource_id == resource_id)
                .ok_or_else(|| unknown_entity_error(idx, "resource", resource_id.as_str()))?;
            res.unit_cost = unit_cost.clone();
        }
        ScenarioChange::ModifyAssignmentQuantities {
            resource_assignment_id,
            planned_quantity,
            actual_quantity,
            remaining_quantity,
            planned_cost,
            actual_cost,
            remaining_cost,
        } => {
            let asn = model
                .resource_assignments
                .iter_mut()
                .find(|a| &a.resource_assignment_id == resource_assignment_id)
                .ok_or_else(|| {
                    unknown_entity_error(
                        idx,
                        "resource_assignment",
                        resource_assignment_id.as_str(),
                    )
                })?;
            if let Some(q) = planned_quantity {
                asn.planned_quantity = Some(*q);
            }
            if let Some(q) = actual_quantity {
                asn.actual_quantity = Some(*q);
            }
            if let Some(q) = remaining_quantity {
                asn.remaining_quantity = Some(*q);
            }
            if let Some(ref c) = planned_cost {
                asn.planned_cost = c.clone();
            }
            if let Some(ref c) = actual_cost {
                asn.actual_cost = c.clone();
            }
            if let Some(ref c) = remaining_cost {
                asn.remaining_cost = c.clone();
            }
        }
    }
    Ok(())
}

fn unknown_entity_error(idx: usize, kind: &str, id: &str) -> SchedulingToolError {
    SchedulingToolError::new(
        SchedulingErrorKind::InvalidRequest,
        "SCENARIO_UNKNOWN_ENTITY_ID",
        format!("Change #{idx}: {kind} '{id}' does not exist in baseline schedule model"),
    )
}

fn compute_cpm_delta(
    baseline: &ScheduleCalculationOutput,
    target: &ScheduleCalculationOutput,
    max_detail_items: usize,
) -> CpmComparisonDelta {
    let b_start = baseline.result.metadata.calculated_project_start.ticks();
    let t_start = target.result.metadata.calculated_project_start.ticks();
    let b_finish = baseline.result.metadata.calculated_project_finish.ticks();
    let t_finish = target.result.metadata.calculated_project_finish.ticks();
    let b_dur = b_finish.saturating_sub(b_start);
    let t_dur = t_finish.saturating_sub(t_start);

    let newly_critical_activity_ids: Vec<ActivityId> = target
        .critical_activity_ids
        .difference(&baseline.critical_activity_ids)
        .cloned()
        .collect();
    let no_longer_critical_activity_ids: Vec<ActivityId> = baseline
        .critical_activity_ids
        .difference(&target.critical_activity_ids)
        .cloned()
        .collect();

    let mut changed_activity_deltas = Vec::new();
    let mut changed_activity_deltas_truncated = false;

    for (act_id, b_res) in &baseline.result.activity_results {
        let Some(t_res) = target.result.activity_results.get(act_id) else {
            continue;
        };
        let es_delta = t_res
            .early_start
            .ticks()
            .saturating_sub(b_res.early_start.ticks());
        let ef_delta = t_res
            .early_finish
            .ticks()
            .saturating_sub(b_res.early_finish.ticks());
        let tf_delta = t_res
            .total_float
            .ticks()
            .saturating_sub(b_res.total_float.ticks());
        if es_delta != 0 || ef_delta != 0 || tf_delta != 0 || b_res.is_critical != t_res.is_critical
        {
            if changed_activity_deltas.len() >= max_detail_items {
                changed_activity_deltas_truncated = true;
                break;
            }
            changed_activity_deltas.push(ActivityCpmDelta {
                activity_id: act_id.clone(),
                baseline_early_start_ticks: b_res.early_start.ticks(),
                target_early_start_ticks: t_res.early_start.ticks(),
                early_start_delta_ticks: es_delta,
                baseline_early_finish_ticks: b_res.early_finish.ticks(),
                target_early_finish_ticks: t_res.early_finish.ticks(),
                early_finish_delta_ticks: ef_delta,
                baseline_total_float_ticks: b_res.total_float.ticks(),
                target_total_float_ticks: t_res.total_float.ticks(),
                total_float_delta_ticks: tf_delta,
                baseline_is_critical: b_res.is_critical,
                target_is_critical: t_res.is_critical,
            });
        }
    }

    CpmComparisonDelta {
        baseline_project_start_ticks: b_start,
        target_project_start_ticks: t_start,
        baseline_project_finish_ticks: b_finish,
        target_project_finish_ticks: t_finish,
        project_finish_delta_ticks: t_finish.saturating_sub(b_finish),
        baseline_total_duration_ticks: b_dur,
        target_total_duration_ticks: t_dur,
        project_duration_delta_ticks: t_dur.saturating_sub(b_dur),
        newly_critical_activity_ids,
        no_longer_critical_activity_ids,
        changed_activity_deltas,
        changed_activity_deltas_truncated,
    }
}

fn compute_cost_delta(
    baseline: &CostCalculationOutput,
    target: &CostCalculationOutput,
) -> Result<CostComparisonDelta, SchedulingToolError> {
    let b_planned = &baseline.result.aggregation.project_totals.planned;
    let t_planned = &target.result.aggregation.project_totals.planned;

    let mut currencies: BTreeSet<CurrencyCode> = b_planned
        .known_totals_by_currency
        .keys()
        .chain(t_planned.known_totals_by_currency.keys())
        .cloned()
        .collect();

    let mut planned_by_currency_deltas = Vec::new();
    for curr in currencies.drain_first() {
        let b_val = b_planned
            .known_totals_by_currency
            .get(&curr)
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let t_val = t_planned
            .known_totals_by_currency
            .get(&curr)
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let delta_planned = if b_planned.is_complete && t_planned.is_complete {
            Some(t_val.checked_sub(b_val).map_err(|e| {
                SchedulingToolError::new(
                    SchedulingErrorKind::CostCalculationFailure,
                    "COST_DELTA_ARITHMETIC_ERROR",
                    e.to_string(),
                )
            })?)
        } else {
            None
        };
        planned_by_currency_deltas.push(CurrencyPlannedCostDelta {
            currency: curr,
            baseline_planned: b_val,
            target_planned: t_val,
            delta_planned,
            baseline_complete: b_planned.is_complete,
            target_complete: t_planned.is_complete,
        });
    }

    Ok(CostComparisonDelta {
        baseline_unknown_planned_items: b_planned.unknown_item_count,
        target_unknown_planned_items: t_planned.unknown_item_count,
        baseline_planned_complete: b_planned.is_complete,
        target_planned_complete: t_planned.is_complete,
        planned_by_currency_deltas,
    })
}

trait DrainFirstExt<T> {
    fn drain_first(&mut self) -> Vec<T>;
}

impl<T: Ord> DrainFirstExt<T> for BTreeSet<T> {
    fn drain_first(&mut self) -> Vec<T> {
        let mut out = Vec::with_capacity(self.len());
        while let Some(item) = self.pop_first() {
            out.push(item);
        }
        out
    }
}

fn compute_structural_diff(
    baseline: &ScheduleModel,
    target: &ScheduleModel,
    baseline_sha256: &str,
    target_sha256: &str,
    max_detail_items: usize,
) -> StructuralScheduleDiff {
    let b_wbs: BTreeSet<&str> = baseline.wbs.iter().map(|w| w.wbs_id.as_str()).collect();
    let t_wbs: BTreeSet<&str> = target.wbs.iter().map(|w| w.wbs_id.as_str()).collect();
    let added_wbs_ids: Vec<String> = t_wbs
        .difference(&b_wbs)
        .take(max_detail_items)
        .map(|s| (*s).to_string())
        .collect();
    let removed_wbs_ids: Vec<String> = b_wbs
        .difference(&t_wbs)
        .take(max_detail_items)
        .map(|s| (*s).to_string())
        .collect();

    let b_acts: BTreeMap<&ActivityId, _> = baseline
        .activities
        .iter()
        .map(|a| (&a.activity_id, a))
        .collect();
    let t_acts: BTreeMap<&ActivityId, _> = target
        .activities
        .iter()
        .map(|a| (&a.activity_id, a))
        .collect();

    let mut added_activity_ids = Vec::new();
    let mut removed_activity_ids = Vec::new();
    let mut modified_activities = Vec::new();
    let mut truncated = false;

    for id in t_acts.keys() {
        if !b_acts.contains_key(id) {
            if added_activity_ids.len() < max_detail_items {
                added_activity_ids.push((*id).clone());
            } else {
                truncated = true;
            }
        }
    }
    for (id, b_act) in &b_acts {
        match t_acts.get(id) {
            None => {
                if removed_activity_ids.len() < max_detail_items {
                    removed_activity_ids.push((*id).clone());
                } else {
                    truncated = true;
                }
            }
            Some(t_act) => {
                let mut changed_fields = Vec::new();
                if b_act.activity_code != t_act.activity_code {
                    changed_fields.push("activity_code".to_string());
                }
                if b_act.name != t_act.name {
                    changed_fields.push("name".to_string());
                }
                if b_act.wbs_id != t_act.wbs_id {
                    changed_fields.push("wbs_id".to_string());
                }
                if b_act.original_duration != t_act.original_duration {
                    changed_fields.push("original_duration".to_string());
                }
                if b_act.remaining_duration != t_act.remaining_duration {
                    changed_fields.push("remaining_duration".to_string());
                }
                if b_act.calendar_id != t_act.calendar_id {
                    changed_fields.push("calendar_id".to_string());
                }
                if b_act.status != t_act.status {
                    changed_fields.push("status".to_string());
                }
                if b_act.budgeted_cost != t_act.budgeted_cost {
                    changed_fields.push("budgeted_cost".to_string());
                }
                if b_act.actual_cost != t_act.actual_cost {
                    changed_fields.push("actual_cost".to_string());
                }
                if b_act.remaining_cost != t_act.remaining_cost {
                    changed_fields.push("remaining_cost".to_string());
                }
                if !changed_fields.is_empty() {
                    if modified_activities.len() < max_detail_items {
                        modified_activities.push(ModifiedActivityDiff {
                            activity_id: (*id).clone(),
                            baseline_code: b_act.activity_code.clone(),
                            target_code: t_act.activity_code.clone(),
                            changed_fields,
                        });
                    } else {
                        truncated = true;
                    }
                }
            }
        }
    }

    let b_deps: BTreeMap<&DependencyId, _> = baseline
        .dependencies
        .iter()
        .map(|d| (&d.dependency_id, d))
        .collect();
    let t_deps: BTreeMap<&DependencyId, _> = target
        .dependencies
        .iter()
        .map(|d| (&d.dependency_id, d))
        .collect();
    let added_dependency_ids: Vec<DependencyId> = t_deps
        .keys()
        .filter(|id| !b_deps.contains_key(*id))
        .take(max_detail_items)
        .map(|id| (*id).clone())
        .collect();
    let removed_dependency_ids: Vec<DependencyId> = b_deps
        .keys()
        .filter(|id| !t_deps.contains_key(*id))
        .take(max_detail_items)
        .map(|id| (*id).clone())
        .collect();
    let modified_dependency_ids: Vec<DependencyId> = b_deps
        .iter()
        .filter_map(|(id, bd)| {
            t_deps
                .get(id)
                .filter(|td| *bd != **td)
                .map(|_| (*id).clone())
        })
        .take(max_detail_items)
        .collect();

    let b_cons: BTreeMap<&ConstraintId, _> = baseline
        .constraints
        .iter()
        .map(|c| (&c.constraint_id, c))
        .collect();
    let t_cons: BTreeMap<&ConstraintId, _> = target
        .constraints
        .iter()
        .map(|c| (&c.constraint_id, c))
        .collect();
    let added_constraint_ids: Vec<ConstraintId> = t_cons
        .keys()
        .filter(|id| !b_cons.contains_key(*id))
        .take(max_detail_items)
        .map(|id| (*id).clone())
        .collect();
    let removed_constraint_ids: Vec<ConstraintId> = b_cons
        .keys()
        .filter(|id| !t_cons.contains_key(*id))
        .take(max_detail_items)
        .map(|id| (*id).clone())
        .collect();
    let modified_constraint_ids: Vec<ConstraintId> = b_cons
        .iter()
        .filter_map(|(id, bc)| {
            t_cons
                .get(id)
                .filter(|tc| *bc != **tc)
                .map(|_| (*id).clone())
        })
        .take(max_detail_items)
        .collect();

    StructuralScheduleDiff {
        models_canonically_identical: baseline_sha256 == target_sha256,
        added_wbs_ids,
        removed_wbs_ids,
        added_activity_ids,
        removed_activity_ids,
        modified_activities,
        added_dependency_ids,
        removed_dependency_ids,
        modified_dependency_ids,
        added_constraint_ids,
        removed_constraint_ids,
        modified_constraint_ids,
        diff_lists_truncated: truncated,
    }
}
