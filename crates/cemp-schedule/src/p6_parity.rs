//! P6 CPM parity diagnostics, schedule-settings metadata, and unsupported-boundary inspection.
//!
//! Provides explicit observability when comparing `cemp-schedule` CPM outputs against
//! Oracle Primavera P6 reference outputs or evaluating schedules that contain P6-specific
//! activity classifications not natively modeled by the deterministic CPM pass.

use crate::activity::{ActivityStatus, ActivityType};
use crate::cpm::{run_cpm, CpmConfig, CpmError, CriticalPathMethod, OutOfSequenceMode};
use crate::ids::ActivityId;
use crate::project::ScheduleMode;
use crate::schema::ScheduleModel;
use crate::time::{ScheduleTickInstant, SignedDuration};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Canonical engine identifier emitted with P6 parity profiles.
pub const P6_PARITY_ENGINE_VERSION: &str = "cemp-cpm-h4.v1";

/// Captures the exact CPM calculation settings active for a P6 parity run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct P6ScheduleSettingsProfile {
    pub engine_version: String,
    pub schedule_mode: ScheduleMode,
    pub out_of_sequence_mode: OutOfSequenceMode,
    pub critical_path_method: CriticalPathMethod,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_date: Option<String>,
    pub critical_float_threshold_ticks: i64,
    pub lag_calendar_basis_note: String,
}

impl P6ScheduleSettingsProfile {
    /// Derives the resolved [`P6ScheduleSettingsProfile`] from a [`ScheduleModel`] and [`CpmConfig`].
    pub fn from_model_and_config(model: &ScheduleModel, config: &CpmConfig) -> Self {
        let effective_oos = if config.out_of_sequence_mode != OutOfSequenceMode::RetainedLogic {
            config.out_of_sequence_mode
        } else if model.project.schedule_mode == ScheduleMode::ProgressOverride {
            OutOfSequenceMode::ProgressOverride
        } else {
            OutOfSequenceMode::RetainedLogic
        };

        let bases: BTreeSet<String> = model
            .dependencies
            .iter()
            .map(|d| format!("{:?}", d.lag_calendar_basis))
            .collect();
        let lag_calendar_basis_note = match bases.len() {
            0 => "No dependencies in schedule model".to_string(),
            1 => format!(
                "Uniform LagCalendarBasis across dependencies: {}",
                bases.iter().next().expect("single basis")
            ),
            _ => format!(
                "Per-dependency LagCalendarBasis policies active: {}",
                bases.into_iter().collect::<Vec<_>>().join(", ")
            ),
        };

        let data_date = model
            .project
            .data_date
            .as_ref()
            .map(|dt| serde_json::to_string(dt).unwrap_or_else(|_| format!("{dt:?}")));

        Self {
            engine_version: P6_PARITY_ENGINE_VERSION.to_string(),
            schedule_mode: model.project.schedule_mode,
            out_of_sequence_mode: effective_oos,
            critical_path_method: config.critical_path_method,
            data_date,
            critical_float_threshold_ticks: config.critical_float_threshold.ticks(),
            lag_calendar_basis_note,
        }
    }
}

/// Explicit diagnostic emitted for P6 activity types whose specialized scheduling semantics
/// are outside the single-calendar deterministic CPM task engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UnsupportedSchedulingBoundaryDiagnostic {
    pub activity_id: ActivityId,
    pub activity_type: ActivityType,
    pub code: String,
    pub message: String,
}

/// Scans `model` for activity types that represent explicit scheduling boundaries
/// (`ResourceDependent`, `LevelOfEffort`, `WbsSummary`).
pub fn inspect_unsupported_scheduling_boundaries(
    model: &ScheduleModel,
) -> Vec<UnsupportedSchedulingBoundaryDiagnostic> {
    let mut diagnostics = Vec::new();
    let mut sorted: Vec<_> = model.activities.iter().collect();
    sorted.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));

    for act in sorted {
        let (code, detail) = match act.activity_type {
            ActivityType::TaskDependent
            | ActivityType::StartMilestone
            | ActivityType::FinishMilestone => continue,
            ActivityType::ResourceDependent => (
                "UNSUPPORTED_RESOURCE_DEPENDENT",
                format!(
                    "Activity '{}' has ActivityType::ResourceDependent; deterministic CPM uses activity/default calendar rather than multi-resource calendar leveling",
                    act.activity_id
                ),
            ),
            ActivityType::LevelOfEffort => (
                "UNSUPPORTED_LEVEL_OF_EFFORT",
                format!(
                    "Activity '{}' has ActivityType::LevelOfEffort; LOE hammock spanning across predecessor/successor envelopes is not dynamically resized by CPM",
                    act.activity_id
                ),
            ),
            ActivityType::WbsSummary => (
                "UNSUPPORTED_WBS_SUMMARY",
                format!(
                    "Activity '{}' has ActivityType::WbsSummary; WBS rollup span derivation is outside node-level CPM calculation",
                    act.activity_id
                ),
            ),
        };

        diagnostics.push(UnsupportedSchedulingBoundaryDiagnostic {
            activity_id: act.activity_id.clone(),
            activity_type: act.activity_type,
            code: code.to_string(),
            message: detail,
        });
    }

    diagnostics
}

/// Expected reference CPM outcome for one activity (e.g., hand calculation or P6 export baseline).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ExpectedActivityReference {
    pub activity_id: ActivityId,
    pub early_start: ScheduleTickInstant,
    pub early_finish: ScheduleTickInstant,
    pub late_start: ScheduleTickInstant,
    pub late_finish: ScheduleTickInstant,
    pub total_float: SignedDuration,
    pub free_float: SignedDuration,
    pub is_critical: bool,
}

/// Detailed diagnostic for an activity whose calculated CPM value diverges from reference expectations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct P6ParityMismatch {
    pub activity_id: ActivityId,
    pub first_differing_field: String,
    pub expected_value: String,
    pub actual_value: String,
    pub effective_calendar_id: String,
    pub incoming_lag_bases: Vec<String>,
    pub driving_relationships: Vec<String>,
}

/// Structured P6 parity evaluation report including settings profile, unsupported boundary
/// diagnostics, and exact per-activity mismatch explanations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CpmParityReport {
    pub settings_profile: P6ScheduleSettingsProfile,
    pub unsupported_boundaries: Vec<UnsupportedSchedulingBoundaryDiagnostic>,
    pub mismatches: Vec<P6ParityMismatch>,
    pub is_exact_match: bool,
}

/// Evaluates [`run_cpm`] against expected activity reference values and returns structured diagnostics.
pub fn evaluate_cpm_parity(
    model: &ScheduleModel,
    config: &CpmConfig,
    references: &[ExpectedActivityReference],
) -> Result<CpmParityReport, CpmError> {
    let settings_profile = P6ScheduleSettingsProfile::from_model_and_config(model, config);
    let unsupported_boundaries = inspect_unsupported_scheduling_boundaries(model);
    let computation = run_cpm(model, config)?;
    let activity_map: BTreeMap<ActivityId, _> = model
        .activities
        .iter()
        .map(|a| (a.activity_id.clone(), a))
        .collect();

    let mut incoming_by_succ: BTreeMap<&ActivityId, Vec<_>> = BTreeMap::new();
    for dep in &model.dependencies {
        incoming_by_succ
            .entry(&dep.successor_activity_id)
            .or_default()
            .push(dep);
    }

    let mut sorted_refs: Vec<&ExpectedActivityReference> = references.iter().collect();
    sorted_refs.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));

    let mut mismatches = Vec::new();
    for expected in sorted_refs {
        let act = activity_map.get(&expected.activity_id).copied();
        let effective_calendar_id = if let Some(act) = act {
            act.calendar_id
                .as_ref()
                .or(model.project.default_calendar_id.as_ref())
                .map_or_else(|| "<implicit-default>".to_string(), ToString::to_string)
        } else {
            "<unknown-activity>".to_string()
        };

        let mut incoming_lag_bases = Vec::new();
        let mut driving_relationships = Vec::new();
        if let Some(deps) = incoming_by_succ.get(&expected.activity_id) {
            let mut sorted_deps = deps.clone();
            sorted_deps.sort_by(|a, b| a.dependency_id.cmp(&b.dependency_id));
            for dep in sorted_deps {
                let basis_str = format!("{:?}", dep.lag_calendar_basis);
                if !incoming_lag_bases.contains(&basis_str) {
                    incoming_lag_bases.push(basis_str.clone());
                }
                let pred_status = activity_map
                    .get(&dep.predecessor_activity_id)
                    .map(|a| a.status);
                let is_oos_suppressed = matches!(
                    settings_profile.out_of_sequence_mode,
                    OutOfSequenceMode::ProgressOverride | OutOfSequenceMode::ActualDates
                ) && act.is_some_and(|a| {
                    matches!(
                        a.status,
                        ActivityStatus::InProgress | ActivityStatus::Completed
                    )
                }) && pred_status
                    .is_some_and(|s| s != ActivityStatus::Completed);

                if !is_oos_suppressed
                    && (computation
                        .critical_dependency_ids
                        .contains(&dep.dependency_id)
                        || computation
                            .result
                            .activity_results
                            .get(&dep.predecessor_activity_id)
                            .is_some_and(|r| {
                                computation
                                    .result
                                    .activity_results
                                    .get(&expected.activity_id)
                                    .is_some_and(|s| r.early_finish == s.early_start)
                            }))
                {
                    driving_relationships.push(format!(
                        "{}: {} -> {} ({:?}, lag={}s, {})",
                        dep.dependency_id,
                        dep.predecessor_activity_id,
                        dep.successor_activity_id,
                        dep.relationship_type,
                        dep.lag.ticks(),
                        basis_str
                    ));
                }
            }
        }

        let Some(actual) = computation
            .result
            .activity_results
            .get(&expected.activity_id)
        else {
            mismatches.push(P6ParityMismatch {
                activity_id: expected.activity_id.clone(),
                first_differing_field: "missing_in_actual".to_string(),
                expected_value: format!("es={}", expected.early_start.ticks()),
                actual_value: "<missing>".to_string(),
                effective_calendar_id,
                incoming_lag_bases,
                driving_relationships,
            });
            continue;
        };

        let first_diff = if actual.early_start != expected.early_start {
            Some((
                "early_start",
                expected.early_start.ticks().to_string(),
                actual.early_start.ticks().to_string(),
            ))
        } else if actual.early_finish != expected.early_finish {
            Some((
                "early_finish",
                expected.early_finish.ticks().to_string(),
                actual.early_finish.ticks().to_string(),
            ))
        } else if actual.late_start != expected.late_start {
            Some((
                "late_start",
                expected.late_start.ticks().to_string(),
                actual.late_start.ticks().to_string(),
            ))
        } else if actual.late_finish != expected.late_finish {
            Some((
                "late_finish",
                expected.late_finish.ticks().to_string(),
                actual.late_finish.ticks().to_string(),
            ))
        } else if actual.total_float != expected.total_float {
            Some((
                "total_float",
                expected.total_float.ticks().to_string(),
                actual.total_float.ticks().to_string(),
            ))
        } else if actual.free_float != expected.free_float {
            Some((
                "free_float",
                expected.free_float.ticks().to_string(),
                actual.free_float.ticks().to_string(),
            ))
        } else if actual.is_critical != expected.is_critical {
            Some((
                "is_critical",
                expected.is_critical.to_string(),
                actual.is_critical.to_string(),
            ))
        } else {
            None
        };

        if let Some((field, exp_v, act_v)) = first_diff {
            mismatches.push(P6ParityMismatch {
                activity_id: expected.activity_id.clone(),
                first_differing_field: field.to_string(),
                expected_value: exp_v,
                actual_value: act_v,
                effective_calendar_id,
                incoming_lag_bases,
                driving_relationships,
            });
        }
    }

    let is_exact_match = mismatches.is_empty();
    Ok(CpmParityReport {
        settings_profile,
        unsupported_boundaries,
        mismatches,
        is_exact_match,
    })
}
