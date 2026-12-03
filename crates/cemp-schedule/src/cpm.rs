//! Deterministic Critical Path Method (CPM) engine.
//!
//! Performs forward pass (`ES`, `EF`), backward pass (`LS`, `LF`), ALAP
//! adjustment, working-time Total Float, relationship-aware Free Float, driving
//! critical edge identification, and bounded deterministic critical path
//! enumeration using integer-second epoch ticks ([`ScheduleTickInstant`]).

use crate::activity::{Activity, ActivityStatus};
use crate::calendar_engine::{
    resolve_project_datetime, CalendarEngineError, CalendarRegistry, CompiledCalendar,
    DateResolutionRole,
};
use crate::constraints_engine::{
    collect_preferred_deviations, resolve_constraints, ActivityConstraintEnvelope,
    ConstraintDeviation, ConstraintError,
};
use crate::dependency::RelationshipType;
use crate::graph::{DagEdge, GraphError, ScheduleDag};
use crate::ids::{ActivityId, CriticalPathId, DependencyId};
use crate::project::ScheduleMode;
use crate::result::{
    CpmActivityResult, CpmCalculationMetadata, CriticalPathSummary, ScheduleCalculationResult,
};
use crate::schema::{
    ScheduleModel, ScheduleSchemaError, SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION,
};
use crate::time::{
    ScheduleDuration, ScheduleTickInstant, ScheduleTimeError, SignedDuration, TimeZoneId,
    TimestampUtc, CANONICAL_TICK_SECONDS,
};
use chrono::Utc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use thiserror::Error;

/// Default upper limit for enumerated distinct critical paths before truncation.
pub const DEFAULT_MAX_CRITICAL_PATHS: usize = 128;

/// Strategy for handling out-of-sequence progressed activities during CPM.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
    Default,
)]
#[serde(rename_all = "snake_case")]
pub enum OutOfSequenceMode {
    /// Preserve incoming predecessor logic on remaining work (P6 Retained Logic).
    #[default]
    RetainedLogic,
    /// Ignore incomplete predecessor constraints on activities already started/completed (P6 Progress Override).
    ProgressOverride,
    /// Anchor started activities to recorded actual start dates while scheduling remaining work from data date.
    ActualDates,
}

/// Criterion used to classify activities as critical.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
    Default,
)]
#[serde(rename_all = "snake_case")]
pub enum CriticalPathMethod {
    /// Any activity with `total_float <= critical_float_threshold` is critical.
    #[default]
    TotalFloatThreshold,
    /// Only activities along zero-driving-slack chains reaching calculated project finish are critical.
    LongestPath,
}

/// A deterministic ranked float path terminating at a selected target activity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MultipleFloatPath {
    /// 1-based rank (`1` = smallest float / most driving path to the target activity).
    pub path_rank: usize,
    /// Terminal target activity for which multiple float paths were evaluated.
    pub target_activity_id: ActivityId,
    /// Accumulated float along this path (`total_float(target) + sum(edge_slack)`).
    pub float_ticks: SignedDuration,
    /// Ordered sequence of activity IDs from chain start to `target_activity_id`.
    pub activity_ids: Vec<ActivityId>,
}

/// Configuration options controlling CPM execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpmConfig {
    /// Maximum Total Float (inclusive) treated as critical. Defaults to `0` seconds.
    pub critical_float_threshold: SignedDuration,
    /// Maximum number of distinct critical paths enumerated before truncating with a warning.
    pub max_critical_paths: usize,
    /// Optional fixed calculation timestamp for byte-for-byte reproducible metadata.
    pub calculation_timestamp: Option<TimestampUtc>,
    /// Out-of-sequence scheduling mode (`RetainedLogic`, `ProgressOverride`, or `ActualDates`).
    pub out_of_sequence_mode: OutOfSequenceMode,
    /// Critical path selection criterion (`TotalFloatThreshold` or `LongestPath`).
    pub critical_path_method: CriticalPathMethod,
}

impl Default for CpmConfig {
    fn default() -> Self {
        Self {
            critical_float_threshold: SignedDuration::ZERO,
            max_critical_paths: DEFAULT_MAX_CRITICAL_PATHS,
            calculation_timestamp: None,
            out_of_sequence_mode: OutOfSequenceMode::RetainedLogic,
            critical_path_method: CriticalPathMethod::TotalFloatThreshold,
        }
    }
}

/// Errors raised during CPM scheduling.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum CpmError {
    #[error(transparent)]
    Calendar(#[from] CalendarEngineError),
    #[error(transparent)]
    Graph(#[from] GraphError),
    #[error(transparent)]
    Constraint(#[from] ConstraintError),
    #[error(transparent)]
    Time(#[from] ScheduleTimeError),
    #[error("Schedule schema serialization error: {0}")]
    Schema(String),
    #[error("Project is missing explicit project_start required for deterministic CPM")]
    MissingProjectStart,
    #[error("Invalid critical path identifier '{0}'")]
    InvalidCriticalPathId(String),
    #[error("Invalid CPM configuration: {reason}")]
    InvalidConfig { reason: String },
    #[error("Target activity '{0}' was not found in schedule model")]
    UnknownTargetActivity(ActivityId),
}

impl From<ScheduleSchemaError> for CpmError {
    fn from(err: ScheduleSchemaError) -> Self {
        Self::Schema(err.to_string())
    }
}

/// Complete internal CPM output before wrapping in higher-level analysis envelopes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpmComputation {
    pub result: ScheduleCalculationResult,
    pub critical_activity_ids: BTreeSet<ActivityId>,
    pub critical_dependency_ids: BTreeSet<DependencyId>,
    pub critical_paths_truncated: bool,
    pub constraint_deviations: Vec<ConstraintDeviation>,
}

/// Runs deterministic forward/backward pass CPM on a validated [`ScheduleModel`].
pub fn run_cpm(model: &ScheduleModel, config: &CpmConfig) -> Result<CpmComputation, CpmError> {
    if config.max_critical_paths == 0 {
        return Err(CpmError::InvalidConfig {
            reason: "max_critical_paths must be >= 1".to_string(),
        });
    }

    let registry = CalendarRegistry::from_model(model)?;
    let dag = ScheduleDag::build(model)?;

    let activity_map: BTreeMap<ActivityId, &Activity> = model
        .activities
        .iter()
        .map(|a| (a.activity_id.clone(), a))
        .collect();
    let act_cals: BTreeMap<ActivityId, &CompiledCalendar> = activity_map
        .iter()
        .map(|(id, act)| Ok((id.clone(), registry.resolve_for_activity(act)?)))
        .collect::<Result<_, CalendarEngineError>>()?;

    let resolved_constraints = resolve_constraints(model, &registry, &activity_map)?;
    let effective_oos = resolve_effective_oos(model, config);
    let is_progressed = is_progressed_schedule(model, effective_oos);

    let default_cal = registry.default_calendar();
    let project_tz = model.project.time_zone.as_ref();
    let project_start_dt = model
        .project
        .project_start
        .as_ref()
        .ok_or(CpmError::MissingProjectStart)?;

    let mut project_start = resolve_project_datetime(
        project_start_dt,
        default_cal,
        project_tz,
        DateResolutionRole::StartBoundary,
        "project.project_start",
    )?;
    if let Some(min_start) = resolved_constraints.project.start_min {
        project_start = project_start.max(min_start);
    }

    let data_date = if is_progressed {
        if let Some(ref dd) = model.project.data_date {
            Some(resolve_project_datetime(
                dd,
                default_cal,
                project_tz,
                DateResolutionRole::StartBoundary,
                "project.data_date",
            )?)
        } else {
            Some(project_start)
        }
    } else {
        None
    };

    // 1. Forward Pass (ES, EF)
    let mut early_dates: BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)> =
        BTreeMap::new();

    for act_id in dag.topological_order() {
        let activity = activity_map[act_id];
        let cal = act_cals[act_id];
        let env = &resolved_constraints.activities[act_id];
        let (es, ef) = compute_forward_activity(
            act_id,
            activity,
            cal,
            env,
            dag.incoming(act_id),
            project_start,
            data_date,
            effective_oos,
            is_progressed,
            project_tz,
            &activity_map,
            &early_dates,
            &act_cals,
            &registry,
        )?;
        early_dates.insert(act_id.clone(), (es, ef));
    }

    let calculated_project_start = early_dates
        .values()
        .map(|(es, _)| *es)
        .min()
        .unwrap_or(project_start);
    let calculated_project_finish = early_dates
        .values()
        .map(|(_, ef)| *ef)
        .max()
        .unwrap_or(project_start);

    // Determine planned / contractual finish target for the Backward Pass anchor.
    let planned_finish = model
        .project
        .planned_project_finish
        .as_ref()
        .map(|dt| {
            resolve_project_datetime(
                dt,
                default_cal,
                project_tz,
                DateResolutionRole::FinishBoundary,
                "project.planned_project_finish",
            )
        })
        .transpose()?;

    if let Some((ref mf_id, mf_t)) = resolved_constraints.project.mandatory_finish {
        if calculated_project_finish > mf_t {
            return Err(CpmError::Constraint(
                ConstraintError::HardConstraintConflict {
                    constraint_ids: vec![mf_id.clone()],
                    scope: format!("project '{}'", model.project.project_id),
                    reason: format!(
                        "Calculated project finish ({}) exceeds project MandatoryFinish ({})",
                        calculated_project_finish.ticks(),
                        mf_t.ticks()
                    ),
                },
            ));
        }
    }

    let mut backward_anchor = match (planned_finish, resolved_constraints.project.finish_max) {
        (Some(pf), Some(cmax)) => pf.min(cmax),
        (Some(pf), None) => pf,
        (None, Some(cmax)) => cmax,
        (None, None) => calculated_project_finish,
    };
    if let Some(pmin) = resolved_constraints.project.finish_min {
        if planned_finish.is_none() && resolved_constraints.project.finish_max.is_none() {
            backward_anchor = backward_anchor.max(pmin);
        }
    }

    // 2. Backward Pass (LS, LF)
    let mut late_dates: BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)> =
        BTreeMap::new();

    for act_id in dag.reverse_topological_order() {
        let activity = activity_map[act_id];
        if is_progressed && activity.status == ActivityStatus::Completed {
            late_dates.insert(act_id.clone(), early_dates[act_id]);
            continue;
        }
        let cal = act_cals[act_id];
        let env = &resolved_constraints.activities[act_id];
        let (ls, lf) = compute_backward_activity(
            activity,
            cal,
            env,
            dag.outgoing(act_id),
            backward_anchor,
            effective_oos,
            is_progressed,
            &activity_map,
            &late_dates,
            &act_cals,
            &registry,
        )?;
        late_dates.insert(act_id.clone(), (ls, lf));
    }

    // 3. Post-backward AsLateAsPossible (ALAP) adjustment
    for act_id in dag.reverse_topological_order() {
        let activity = activity_map[act_id];
        if is_progressed && activity.status == ActivityStatus::Completed {
            continue;
        }
        let env = &resolved_constraints.activities[act_id];
        if !env.as_late_as_possible {
            continue;
        }
        let cal = act_cals[act_id];
        let (_, lf) = late_dates[act_id];
        let pushed = compute_alap_early_dates(
            activity,
            cal,
            env,
            dag.outgoing(act_id),
            early_dates[act_id],
            lf,
            backward_anchor,
            &early_dates,
            &act_cals,
            &registry,
        )?;
        early_dates.insert(act_id.clone(), pushed);
    }

    // 4. Total Float & Relationship-Aware Free Float
    let mut total_floats: BTreeMap<ActivityId, SignedDuration> = BTreeMap::new();
    let mut free_floats: BTreeMap<ActivityId, SignedDuration> = BTreeMap::new();
    let mut critical_activity_ids = BTreeSet::new();

    for act_id in dag.topological_order() {
        let activity = activity_map[act_id];
        let cal = act_cals[act_id];
        let (es, ef) = early_dates[act_id];
        let (ls, lf) = late_dates[act_id];

        let (tf, ff) = if is_progressed && activity.status == ActivityStatus::Completed {
            (SignedDuration::ZERO, SignedDuration::ZERO)
        } else {
            let tf = if is_progressed
                && matches!(
                    activity.status,
                    ActivityStatus::InProgress | ActivityStatus::Suspended
                ) {
                cal.working_duration_between(ef, lf)?
            } else {
                cal.working_duration_between(es, ls)?
            };
            let ff = compute_free_float(
                act_id,
                cal,
                es,
                ef,
                dag.outgoing(act_id),
                backward_anchor,
                effective_oos,
                is_progressed,
                &activity_map,
                &early_dates,
                &act_cals,
                &registry,
            )?;
            (tf, ff)
        };

        if config.critical_path_method == CriticalPathMethod::TotalFloatThreshold
            && !(is_progressed && activity.status == ActivityStatus::Completed)
            && tf <= config.critical_float_threshold
        {
            critical_activity_ids.insert(act_id.clone());
        }
        total_floats.insert(act_id.clone(), tf);
        free_floats.insert(act_id.clone(), ff);
    }

    if config.critical_path_method == CriticalPathMethod::LongestPath {
        critical_activity_ids = compute_longest_path_activities(
            &dag,
            &activity_map,
            &early_dates,
            &act_cals,
            &registry,
            calculated_project_finish,
            effective_oos,
            is_progressed,
        )?;
    }

    // 5. Driving critical edges & bounded multi-critical-path enumeration
    let (critical_edges, critical_dependency_ids) = identify_critical_edges(
        &dag,
        &critical_activity_ids,
        effective_oos,
        is_progressed,
        &activity_map,
        &early_dates,
        &act_cals,
        &registry,
    )?;

    let (critical_paths, critical_paths_truncated) = enumerate_critical_paths(
        &dag,
        &critical_activity_ids,
        &critical_edges,
        &early_dates,
        &total_floats,
        default_cal,
        config.max_critical_paths,
    )?;

    let mut activity_critical_path_ids: BTreeMap<ActivityId, Vec<CriticalPathId>> = BTreeMap::new();
    for cp in &critical_paths {
        for act_id in &cp.activity_ids {
            activity_critical_path_ids
                .entry(act_id.clone())
                .or_default()
                .push(cp.critical_path_id.clone());
        }
    }

    let mut activity_results = BTreeMap::new();
    for act_id in activity_map.keys() {
        let (early_start, early_finish) = early_dates[act_id];
        let (late_start, late_finish) = late_dates[act_id];
        let total_float = total_floats[act_id];
        let free_float = free_floats[act_id];
        let is_critical = critical_activity_ids.contains(act_id);
        let critical_path_ids = activity_critical_path_ids
            .remove(act_id)
            .unwrap_or_default();

        activity_results.insert(
            act_id.clone(),
            CpmActivityResult {
                activity_id: act_id.clone(),
                early_start,
                early_finish,
                late_start,
                late_finish,
                total_float,
                free_float,
                is_critical,
                critical_path_ids,
            },
        );
    }

    let constraint_deviations = collect_preferred_deviations(
        &resolved_constraints,
        &early_dates,
        calculated_project_start,
        calculated_project_finish,
    );

    let mut warnings = Vec::new();
    if critical_paths_truncated {
        warnings.push(format!(
            "Critical path enumeration truncated at max_critical_paths={}",
            config.max_critical_paths
        ));
    }
    for dev in &constraint_deviations {
        warnings.push(dev.message.clone());
    }
    if dag.connected_components().len() > 1 {
        warnings.push(format!(
            "Schedule graph contains {} disconnected sub-networks",
            dag.connected_components().len()
        ));
    }

    let source_model_sha256 = compute_input_model_sha256(model)?;

    let calculated_at = config
        .calculation_timestamp
        .unwrap_or_else(|| TimestampUtc(Utc::now()));

    let result = ScheduleCalculationResult {
        schema_version: SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION.to_string(),
        project_id: model.project.project_id.clone(),
        source_schedule_revision: model.revision.schedule_revision,
        source_model_sha256,
        metadata: CpmCalculationMetadata {
            engine_name: "cemp-schedule-cpm".to_string(),
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            tick_resolution_seconds: u32::try_from(CANONICAL_TICK_SECONDS)
                .map_err(|_| ScheduleTimeError::ArithmeticOverflow)?,
            critical_float_threshold: config.critical_float_threshold,
            calculated_at,
            calculated_project_start,
            calculated_project_finish,
            warnings,
        },
        activity_results,
        critical_paths,
    };

    Ok(CpmComputation {
        result,
        critical_activity_ids,
        critical_dependency_ids,
        critical_paths_truncated,
        constraint_deviations,
    })
}

fn resolve_effective_oos(model: &ScheduleModel, config: &CpmConfig) -> OutOfSequenceMode {
    if config.out_of_sequence_mode != OutOfSequenceMode::RetainedLogic {
        config.out_of_sequence_mode
    } else if model.project.schedule_mode == ScheduleMode::ProgressOverride {
        OutOfSequenceMode::ProgressOverride
    } else {
        OutOfSequenceMode::RetainedLogic
    }
}

fn is_progressed_schedule(model: &ScheduleModel, effective_oos: OutOfSequenceMode) -> bool {
    model.project.data_date.is_some()
        || matches!(
            model.project.schedule_mode,
            ScheduleMode::RetainedLogic | ScheduleMode::ProgressOverride
        )
        || model
            .activities
            .iter()
            .any(|a| a.status != ActivityStatus::NotStarted)
        || effective_oos != OutOfSequenceMode::RetainedLogic
}

fn remaining_or_original_duration(activity: &Activity, is_progressed: bool) -> ScheduleDuration {
    if is_progressed
        && matches!(
            activity.status,
            ActivityStatus::InProgress | ActivityStatus::Suspended
        )
    {
        activity
            .remaining_duration
            .unwrap_or(activity.original_duration)
    } else {
        activity.original_duration
    }
}

fn edge_active_for_oos(
    pred: &Activity,
    succ: &Activity,
    effective_oos: OutOfSequenceMode,
    is_progressed: bool,
) -> bool {
    if is_progressed
        && matches!(
            effective_oos,
            OutOfSequenceMode::ProgressOverride | OutOfSequenceMode::ActualDates
        )
        && matches!(
            succ.status,
            ActivityStatus::InProgress | ActivityStatus::Completed
        )
        && pred.status != ActivityStatus::Completed
    {
        return false;
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn compute_forward_activity(
    act_id: &ActivityId,
    activity: &Activity,
    cal: &CompiledCalendar,
    env: &ActivityConstraintEnvelope,
    incoming: &[DagEdge],
    project_start: ScheduleTickInstant,
    data_date: Option<ScheduleTickInstant>,
    effective_oos: OutOfSequenceMode,
    is_progressed: bool,
    project_tz: Option<&TimeZoneId>,
    activity_map: &BTreeMap<ActivityId, &Activity>,
    early_dates: &BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)>,
    act_cals: &BTreeMap<ActivityId, &CompiledCalendar>,
    registry: &CalendarRegistry,
) -> Result<(ScheduleTickInstant, ScheduleTickInstant), CpmError> {
    if is_progressed && activity.status == ActivityStatus::Completed {
        let es = match activity
            .actual_start
            .as_ref()
            .or(activity.planned_start.as_ref())
        {
            Some(dt) => resolve_project_datetime(
                dt,
                Some(cal),
                project_tz,
                DateResolutionRole::StartBoundary,
                "activity.actual_start",
            )?,
            None => project_start,
        };
        let ef = match activity
            .actual_finish
            .as_ref()
            .or(activity.planned_finish.as_ref())
        {
            Some(dt) => resolve_project_datetime(
                dt,
                Some(cal),
                project_tz,
                DateResolutionRole::FinishBoundary,
                "activity.actual_finish",
            )?,
            None => es,
        };
        return Ok((es, ef.max(es)));
    }

    let dur = remaining_or_original_duration(activity, is_progressed);
    let mut es_cand = project_start;
    if let Some(dd) = data_date {
        es_cand = es_cand.max(dd);
    }
    if let Some(es_min) = env.hard_es_min {
        es_cand = es_cand.max(es_min);
    }

    let mut ef_floor = env.hard_ef_min;
    for edge in incoming {
        let pred = activity_map[&edge.predecessor_activity_id];
        if !edge_active_for_oos(pred, activity, effective_oos, is_progressed) {
            continue;
        }
        let (es_p, ef_p) = early_dates[&edge.predecessor_activity_id];
        let pred_cal = act_cals[&edge.predecessor_activity_id];
        let lag_cal = registry.resolve_lag_basis(&edge.lag_calendar_basis, pred_cal, cal)?;
        match edge.relationship_type {
            RelationshipType::Fs => {
                let req = lag_cal.apply_lag(ef_p, edge.lag)?;
                es_cand = es_cand.max(req);
            }
            RelationshipType::Ss => {
                let req = lag_cal.apply_lag(es_p, edge.lag)?;
                es_cand = es_cand.max(req);
            }
            RelationshipType::Ff => {
                let req = lag_cal.apply_lag(ef_p, edge.lag)?;
                ef_floor = Some(ef_floor.map_or(req, |cur| cur.max(req)));
            }
            RelationshipType::Sf => {
                let req = lag_cal.apply_lag(es_p, edge.lag)?;
                ef_floor = Some(ef_floor.map_or(req, |cur| cur.max(req)));
            }
        }
    }

    if let Some((ref ms_id, ms_t)) = env.mandatory_start {
        if es_cand > ms_t {
            return Err(CpmError::Constraint(
                ConstraintError::HardConstraintConflict {
                    constraint_ids: vec![ms_id.clone()],
                    scope: format!("activity '{}'", act_id),
                    reason: format!(
                        "Predecessors or start lower bounds ({}) violate MandatoryStart ({})",
                        es_cand.ticks(),
                        ms_t.ticks()
                    ),
                },
            ));
        }
        es_cand = ms_t;
    }

    let (mut es, mut ef) = if dur.is_zero() {
        let milestone_t = ef_floor.map_or(es_cand, |req_ef| es_cand.max(req_ef));
        (milestone_t, milestone_t)
    } else {
        let mut es = cal.next_working_instant(es_cand)?;
        let mut ef = cal.add_working_duration(es, dur)?;

        if let Some(req_ef) = ef_floor {
            if ef < req_ef {
                let aligned_ef = next_working_finish_instant(cal, req_ef)?;
                let es_from_ef = cal.subtract_working_duration(aligned_ef, dur)?;
                es = es.max(es_from_ef);
                ef = cal.add_working_duration(es, dur)?;
            }
        }
        (es, ef)
    };

    if is_progressed
        && effective_oos == OutOfSequenceMode::ActualDates
        && matches!(
            activity.status,
            ActivityStatus::InProgress | ActivityStatus::Suspended
        )
    {
        if let Some(ref actual_start_dt) = activity.actual_start {
            let actual_start = resolve_project_datetime(
                actual_start_dt,
                Some(cal),
                project_tz,
                DateResolutionRole::StartBoundary,
                "activity.actual_start",
            )?;
            es = actual_start;
            ef = ef.max(es);
        }
    }

    if let Some((ref mf_id, mf_t)) = env.mandatory_finish {
        if ef != mf_t {
            return Err(CpmError::Constraint(
                ConstraintError::HardConstraintConflict {
                    constraint_ids: vec![mf_id.clone()],
                    scope: format!("activity '{}'", act_id),
                    reason: format!(
                        "Calculated early finish ({}) violates MandatoryFinish ({})",
                        ef.ticks(),
                        mf_t.ticks()
                    ),
                },
            ));
        }
    }

    Ok((es, ef))
}

#[allow(clippy::too_many_arguments)]
fn compute_backward_activity(
    activity: &Activity,
    cal: &CompiledCalendar,
    env: &ActivityConstraintEnvelope,
    outgoing: &[DagEdge],
    backward_anchor: ScheduleTickInstant,
    effective_oos: OutOfSequenceMode,
    is_progressed: bool,
    activity_map: &BTreeMap<ActivityId, &Activity>,
    late_dates: &BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)>,
    act_cals: &BTreeMap<ActivityId, &CompiledCalendar>,
    registry: &CalendarRegistry,
) -> Result<(ScheduleTickInstant, ScheduleTickInstant), CpmError> {
    let dur = remaining_or_original_duration(activity, is_progressed);
    let mut lf_cand = backward_anchor;
    if let Some(lf_max) = env.hard_lf_max {
        lf_cand = lf_cand.min(lf_max);
    }

    let mut ls_cap = env.hard_ls_max;
    for edge in outgoing {
        let succ = activity_map[&edge.successor_activity_id];
        if !edge_active_for_oos(activity, succ, effective_oos, is_progressed) {
            continue;
        }
        let (ls_s, lf_s) = late_dates[&edge.successor_activity_id];
        let succ_cal = act_cals[&edge.successor_activity_id];
        let lag_cal = registry.resolve_lag_basis(&edge.lag_calendar_basis, cal, succ_cal)?;
        match edge.relationship_type {
            RelationshipType::Fs => {
                let req = lag_cal.unapply_lag(ls_s, edge.lag)?;
                lf_cand = lf_cand.min(req);
            }
            RelationshipType::Ff => {
                let req = lag_cal.unapply_lag(lf_s, edge.lag)?;
                lf_cand = lf_cand.min(req);
            }
            RelationshipType::Ss => {
                let req = lag_cal.unapply_lag(ls_s, edge.lag)?;
                ls_cap = Some(ls_cap.map_or(req, |cur| cur.min(req)));
            }
            RelationshipType::Sf => {
                let req = lag_cal.unapply_lag(lf_s, edge.lag)?;
                ls_cap = Some(ls_cap.map_or(req, |cur| cur.min(req)));
            }
        }
    }

    if dur.is_zero() {
        let milestone_t = ls_cap.map_or(lf_cand, |req_ls| lf_cand.min(req_ls));
        return Ok((milestone_t, milestone_t));
    }

    let mut lf = cal.previous_working_finish_instant(lf_cand)?;
    let mut ls = cal.subtract_working_duration(lf, dur)?;

    if let Some(req_ls) = ls_cap {
        if ls > req_ls {
            let aligned_ls = cal.previous_working_instant(req_ls)?;
            ls = ls.min(aligned_ls);
            lf = cal.add_working_duration(ls, dur)?;
        }
    }

    Ok((ls, lf))
}

#[allow(clippy::too_many_arguments)]
fn compute_alap_early_dates(
    activity: &Activity,
    cal: &CompiledCalendar,
    env: &ActivityConstraintEnvelope,
    outgoing: &[DagEdge],
    current_early: (ScheduleTickInstant, ScheduleTickInstant),
    late_finish: ScheduleTickInstant,
    backward_anchor: ScheduleTickInstant,
    early_dates: &BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)>,
    act_cals: &BTreeMap<ActivityId, &CompiledCalendar>,
    registry: &CalendarRegistry,
) -> Result<(ScheduleTickInstant, ScheduleTickInstant), CpmError> {
    let dur = activity.original_duration;
    let mut lf_cap = backward_anchor.min(late_finish);
    if let Some(lf_max) = env.hard_lf_max {
        lf_cap = lf_cap.min(lf_max);
    }
    let mut ls_cap = env.hard_ls_max;

    for edge in outgoing {
        let (es_s, ef_s) = early_dates[&edge.successor_activity_id];
        let succ_cal = act_cals[&edge.successor_activity_id];
        let lag_cal = registry.resolve_lag_basis(&edge.lag_calendar_basis, cal, succ_cal)?;
        match edge.relationship_type {
            RelationshipType::Fs => {
                let req = lag_cal.unapply_lag(es_s, edge.lag)?;
                lf_cap = lf_cap.min(req);
            }
            RelationshipType::Ff => {
                let req = lag_cal.unapply_lag(ef_s, edge.lag)?;
                lf_cap = lf_cap.min(req);
            }
            RelationshipType::Ss => {
                let req = lag_cal.unapply_lag(es_s, edge.lag)?;
                ls_cap = Some(ls_cap.map_or(req, |cur| cur.min(req)));
            }
            RelationshipType::Sf => {
                let req = lag_cal.unapply_lag(ef_s, edge.lag)?;
                ls_cap = Some(ls_cap.map_or(req, |cur| cur.min(req)));
            }
        }
    }

    let (pushed_es, pushed_ef) = if dur.is_zero() {
        let t = ls_cap.map_or(lf_cap, |c| lf_cap.min(c));
        (t, t)
    } else {
        let mut lf = cal.previous_working_finish_instant(lf_cap)?;
        let mut ls = cal.subtract_working_duration(lf, dur)?;
        if let Some(req_ls) = ls_cap {
            if ls > req_ls {
                let aligned_ls = cal.previous_working_instant(req_ls)?;
                ls = ls.min(aligned_ls);
                lf = cal.add_working_duration(ls, dur)?;
            }
        }
        (ls, lf)
    };

    // Only push forward without ever going earlier than Forward Pass early dates.
    if pushed_es > current_early.0 {
        Ok((pushed_es, pushed_ef))
    } else {
        Ok(current_early)
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_free_float(
    act_id: &ActivityId,
    cal: &CompiledCalendar,
    es: ScheduleTickInstant,
    ef: ScheduleTickInstant,
    outgoing: &[DagEdge],
    backward_anchor: ScheduleTickInstant,
    effective_oos: OutOfSequenceMode,
    is_progressed: bool,
    activity_map: &BTreeMap<ActivityId, &Activity>,
    early_dates: &BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)>,
    act_cals: &BTreeMap<ActivityId, &CompiledCalendar>,
    registry: &CalendarRegistry,
) -> Result<SignedDuration, CpmError> {
    let pred = activity_map[act_id];
    let mut min_ff: Option<SignedDuration> = None;
    for edge in outgoing {
        let succ = activity_map[&edge.successor_activity_id];
        if !edge_active_for_oos(pred, succ, effective_oos, is_progressed) {
            continue;
        }
        let slack = compute_edge_early_slack(edge, cal, es, ef, early_dates, act_cals, registry)?;
        min_ff = Some(min_ff.map_or(slack, |cur| cur.min(slack)));
    }
    match min_ff {
        Some(ff) => Ok(ff),
        None => Ok(cal.working_duration_between(ef, backward_anchor)?),
    }
}

fn compute_edge_early_slack(
    edge: &DagEdge,
    pred_cal: &CompiledCalendar,
    es_p: ScheduleTickInstant,
    ef_p: ScheduleTickInstant,
    early_dates: &BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)>,
    act_cals: &BTreeMap<ActivityId, &CompiledCalendar>,
    registry: &CalendarRegistry,
) -> Result<SignedDuration, CpmError> {
    let (es_s, ef_s) = early_dates[&edge.successor_activity_id];
    let succ_cal = act_cals[&edge.successor_activity_id];
    let lag_cal = registry.resolve_lag_basis(&edge.lag_calendar_basis, pred_cal, succ_cal)?;

    let slack = match edge.relationship_type {
        RelationshipType::Fs => {
            let max_ef_p = lag_cal.unapply_lag(es_s, edge.lag)?;
            pred_cal.working_duration_between(ef_p, max_ef_p)?
        }
        RelationshipType::Ff => {
            let max_ef_p = lag_cal.unapply_lag(ef_s, edge.lag)?;
            pred_cal.working_duration_between(ef_p, max_ef_p)?
        }
        RelationshipType::Ss => {
            let max_es_p = lag_cal.unapply_lag(es_s, edge.lag)?;
            pred_cal.working_duration_between(es_p, max_es_p)?
        }
        RelationshipType::Sf => {
            let max_es_p = lag_cal.unapply_lag(ef_s, edge.lag)?;
            pred_cal.working_duration_between(es_p, max_es_p)?
        }
    };
    Ok(slack)
}

type CriticalAdjacency<'a> = (
    BTreeMap<ActivityId, Vec<&'a DagEdge>>,
    BTreeSet<DependencyId>,
);

#[allow(clippy::too_many_arguments)]
fn compute_longest_path_activities(
    dag: &ScheduleDag,
    activity_map: &BTreeMap<ActivityId, &Activity>,
    early_dates: &BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)>,
    act_cals: &BTreeMap<ActivityId, &CompiledCalendar>,
    registry: &CalendarRegistry,
    calculated_project_finish: ScheduleTickInstant,
    effective_oos: OutOfSequenceMode,
    is_progressed: bool,
) -> Result<BTreeSet<ActivityId>, CpmError> {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();

    for act_id in dag.reverse_topological_order() {
        let act = activity_map[act_id];
        if is_progressed && act.status == ActivityStatus::Completed {
            continue;
        }
        let (_, ef) = early_dates[act_id];
        if ef == calculated_project_finish && visited.insert(act_id.clone()) {
            queue.push_back(act_id.clone());
        }
    }

    while let Some(succ_id) = queue.pop_front() {
        let succ = activity_map[&succ_id];
        for edge in dag.incoming(&succ_id) {
            let pred_id = &edge.predecessor_activity_id;
            let pred = activity_map[pred_id];
            if is_progressed && pred.status == ActivityStatus::Completed {
                continue;
            }
            if !edge_active_for_oos(pred, succ, effective_oos, is_progressed) {
                continue;
            }
            let pred_cal = act_cals[pred_id];
            let (es_p, ef_p) = early_dates[pred_id];
            let slack = compute_edge_early_slack(
                edge,
                pred_cal,
                es_p,
                ef_p,
                early_dates,
                act_cals,
                registry,
            )?;
            if slack <= SignedDuration::ZERO && visited.insert(pred_id.clone()) {
                queue.push_back(pred_id.clone());
            }
        }
    }

    Ok(visited)
}

#[allow(clippy::too_many_arguments)]
fn identify_critical_edges<'a>(
    dag: &'a ScheduleDag,
    critical_activity_ids: &BTreeSet<ActivityId>,
    effective_oos: OutOfSequenceMode,
    is_progressed: bool,
    activity_map: &BTreeMap<ActivityId, &Activity>,
    early_dates: &BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)>,
    act_cals: &BTreeMap<ActivityId, &CompiledCalendar>,
    registry: &CalendarRegistry,
) -> Result<CriticalAdjacency<'a>, CpmError> {
    let mut adj: BTreeMap<ActivityId, Vec<&'a DagEdge>> = BTreeMap::new();
    let mut crit_deps = BTreeSet::new();

    for pred_id in critical_activity_ids {
        let pred = activity_map[pred_id];
        let pred_cal = act_cals[pred_id];
        let (es_p, ef_p) = early_dates[pred_id];
        let mut crit_out = Vec::new();

        for edge in dag.outgoing(pred_id) {
            if !critical_activity_ids.contains(&edge.successor_activity_id) {
                continue;
            }
            let succ = activity_map[&edge.successor_activity_id];
            if !edge_active_for_oos(pred, succ, effective_oos, is_progressed) {
                continue;
            }
            let slack = compute_edge_early_slack(
                edge,
                pred_cal,
                es_p,
                ef_p,
                early_dates,
                act_cals,
                registry,
            )?;
            if slack <= SignedDuration::ZERO {
                crit_deps.insert(edge.dependency_id.clone());
                crit_out.push(edge);
            }
        }
        adj.insert(pred_id.clone(), crit_out);
    }

    Ok((adj, crit_deps))
}

/// Computes deterministic ranked float paths terminating at `target_activity_id`.
///
/// Paths are ordered deterministically by `(float_ticks, forward_activity_ids)`
/// where `float_ticks` equals `target_total_float + sum(edge_early_slack_ticks)`
/// over active relationships reaching `target_activity_id`.
pub fn compute_multiple_float_paths(
    model: &ScheduleModel,
    config: &CpmConfig,
    target_activity_id: &ActivityId,
    max_paths: usize,
) -> Result<Vec<MultipleFloatPath>, CpmError> {
    let activity_map: BTreeMap<ActivityId, &Activity> = model
        .activities
        .iter()
        .map(|a| (a.activity_id.clone(), a))
        .collect();
    if !activity_map.contains_key(target_activity_id) {
        return Err(CpmError::UnknownTargetActivity(target_activity_id.clone()));
    }
    if max_paths == 0 {
        return Ok(Vec::new());
    }

    let computation = run_cpm(model, config)?;
    let registry = CalendarRegistry::from_model(model)?;
    let dag = ScheduleDag::build(model)?;
    let act_cals: BTreeMap<ActivityId, &CompiledCalendar> = activity_map
        .iter()
        .map(|(id, act)| Ok((id.clone(), registry.resolve_for_activity(act)?)))
        .collect::<Result<_, CalendarEngineError>>()?;

    let effective_oos = resolve_effective_oos(model, config);
    let is_progressed = is_progressed_schedule(model, effective_oos);

    let early_dates: BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)> = computation
        .result
        .activity_results
        .iter()
        .map(|(id, r)| (id.clone(), (r.early_start, r.early_finish)))
        .collect();

    let target_tf = computation.result.activity_results[target_activity_id].total_float;

    // Deterministic best-first expansion from `target_activity_id` backward to chain starts.
    // Keyed by `(accumulated_float_ticks, reversed_activity_ids)` so every rank order is
    // canonical regardless of input activity/dependency slice ordering.
    let mut frontier: BTreeSet<(i64, Vec<ActivityId>)> = BTreeSet::new();
    frontier.insert((target_tf.ticks(), vec![target_activity_id.clone()]));

    let mut ranked: Vec<MultipleFloatPath> = Vec::with_capacity(max_paths.min(64));
    let max_pops = max_paths.saturating_mul(1024).max(4096);
    let mut pops = 0usize;

    while let Some((cost_ticks, rev_path)) = frontier.pop_first() {
        pops += 1;
        if pops > max_pops {
            break;
        }

        let tail = rev_path
            .last()
            .expect("multiple float path frontier entry is non-empty");
        let tail_act = activity_map[tail];

        // Deduplicate multiple parallel dependencies between the same `(pred_id, tail)` pair
        // by taking the tightest (minimum slack) active edge.
        let mut active_preds: BTreeMap<ActivityId, i64> = BTreeMap::new();
        for edge in dag.incoming(tail) {
            let pred_id = &edge.predecessor_activity_id;
            let pred_act = activity_map[pred_id];
            if !edge_active_for_oos(pred_act, tail_act, effective_oos, is_progressed) {
                continue;
            }
            let pred_cal = act_cals[pred_id];
            let (es_p, ef_p) = early_dates[pred_id];
            let slack = compute_edge_early_slack(
                edge,
                pred_cal,
                es_p,
                ef_p,
                &early_dates,
                &act_cals,
                &registry,
            )?
            .ticks()
            .max(0);
            active_preds
                .entry(pred_id.clone())
                .and_modify(|cur| *cur = (*cur).min(slack))
                .or_insert(slack);
        }

        if active_preds.is_empty() {
            let mut forward_path = rev_path;
            forward_path.reverse();
            ranked.push(MultipleFloatPath {
                path_rank: ranked.len() + 1,
                target_activity_id: target_activity_id.clone(),
                float_ticks: SignedDuration::from_seconds(cost_ticks),
                activity_ids: forward_path,
            });
            if ranked.len() >= max_paths {
                break;
            }
            continue;
        }

        for (pred_id, edge_slack_ticks) in active_preds {
            if rev_path.contains(&pred_id) {
                continue;
            }
            let next_cost = cost_ticks.saturating_add(edge_slack_ticks);
            let mut next_rev = rev_path.clone();
            next_rev.push(pred_id);
            frontier.insert((next_cost, next_rev));
        }
    }

    Ok(ranked)
}

fn enumerate_critical_paths(
    dag: &ScheduleDag,
    critical_activity_ids: &BTreeSet<ActivityId>,
    critical_edges: &BTreeMap<ActivityId, Vec<&DagEdge>>,
    early_dates: &BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)>,
    total_floats: &BTreeMap<ActivityId, SignedDuration>,
    default_cal: Option<&CompiledCalendar>,
    max_paths: usize,
) -> Result<(Vec<CriticalPathSummary>, bool), CpmError> {
    if critical_activity_ids.is_empty() {
        return Ok((Vec::new(), false));
    }

    let mut has_crit_in: BTreeSet<ActivityId> = BTreeSet::new();
    for edges in critical_edges.values() {
        for edge in edges {
            has_crit_in.insert(edge.successor_activity_id.clone());
        }
    }

    let start_nodes: Vec<ActivityId> = critical_activity_ids
        .iter()
        .filter(|id| !has_crit_in.contains(*id))
        .cloned()
        .collect();

    let mut collected_paths: Vec<Vec<ActivityId>> = Vec::new();
    let mut truncated = false;

    for start in start_nodes {
        let mut stack = vec![start];
        dfs_critical_paths(
            dag,
            critical_edges,
            &mut stack,
            &mut collected_paths,
            &mut truncated,
            max_paths,
        );
        if truncated {
            break;
        }
    }

    let mut summaries = Vec::with_capacity(collected_paths.len());
    for (idx, path) in collected_paths.into_iter().enumerate() {
        let first_id = path.first().expect("critical path is non-empty");
        let last_id = path.last().expect("critical path is non-empty");
        let path_start = early_dates[first_id].0;
        let path_finish = early_dates[last_id].1;

        let total_duration = if path_finish <= path_start {
            ScheduleDuration::ZERO
        } else if let Some(cal) = default_cal {
            let signed = cal.working_duration_between(path_start, path_finish)?;
            ScheduleDuration::from_seconds(signed.ticks().max(0))?
        } else {
            let diff = path_finish.checked_diff(path_start)?;
            ScheduleDuration::from_seconds(diff.ticks().max(0))?
        };

        let min_tf = path
            .iter()
            .filter_map(|id| total_floats.get(id).copied())
            .min()
            .unwrap_or(SignedDuration::ZERO);

        let critical_path_id = CriticalPathId::new(format!("CP-{:03}", idx + 1))
            .map_err(|e| CpmError::InvalidCriticalPathId(e.to_string()))?;

        summaries.push(CriticalPathSummary {
            critical_path_id,
            activity_ids: path,
            total_duration,
            total_float: min_tf,
        });
    }

    Ok((summaries, truncated))
}

fn dfs_critical_paths(
    _dag: &ScheduleDag,
    critical_edges: &BTreeMap<ActivityId, Vec<&DagEdge>>,
    stack: &mut Vec<ActivityId>,
    out: &mut Vec<Vec<ActivityId>>,
    truncated: &mut bool,
    max_paths: usize,
) {
    if *truncated || stack.is_empty() {
        return;
    }

    let collect_next = |node: &ActivityId| -> Vec<ActivityId> {
        let next_edges = critical_edges.get(node).map(Vec::as_slice).unwrap_or(&[]);
        let mut visited_next: BTreeSet<&ActivityId> = BTreeSet::new();
        next_edges
            .iter()
            .filter_map(|edge| {
                if visited_next.insert(&edge.successor_activity_id) {
                    Some(edge.successor_activity_id.clone())
                } else {
                    None
                }
            })
            .collect()
    };

    let start_next = collect_next(stack.last().expect("DFS stack non-empty"));
    if start_next.is_empty() {
        if out.len() >= max_paths {
            *truncated = true;
            return;
        }
        out.push(stack.clone());
        return;
    }

    // Explicit heap-allocated frame stack prevents call-stack overflow on 10,000+ node chains.
    let mut frames: Vec<(Vec<ActivityId>, usize)> = vec![(start_next, 0)];
    while let Some((next_nodes, idx)) = frames.last_mut() {
        if *truncated {
            break;
        }
        if *idx >= next_nodes.len() {
            frames.pop();
            stack.pop();
            continue;
        }
        let next_id = next_nodes[*idx].clone();
        *idx += 1;

        stack.push(next_id.clone());
        let child_next = collect_next(&next_id);
        if child_next.is_empty() {
            if out.len() >= max_paths {
                *truncated = true;
                stack.pop();
                break;
            }
            out.push(stack.clone());
            stack.pop();
        } else {
            frames.push((child_next, 0));
        }
    }
}

fn next_working_finish_instant(
    cal: &CompiledCalendar,
    instant: ScheduleTickInstant,
) -> Result<ScheduleTickInstant, CalendarEngineError> {
    if cal.is_working_finish_instant(instant)? {
        return Ok(instant);
    }
    let next_start = cal.next_working_instant(instant)?;
    Ok(next_start.checked_add_duration(SignedDuration::from_seconds(1))?)
}

/// Computes the canonical SHA-256 hash of a model's scheduling inputs
/// (excluding `calculation_results` and `revision.model_sha256`).
pub fn compute_input_model_sha256(model: &ScheduleModel) -> Result<String, ScheduleSchemaError> {
    let mut canonical = model.canonicalized();
    canonical.calculation_results = None;
    canonical.revision.model_sha256 = None;
    let bytes = serde_json::to_vec(&canonical)?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}
