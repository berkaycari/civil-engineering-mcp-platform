//! Schedule constraint resolution, feasibility checking, and deviation reporting.
//!
//! Resolves all canonical [`ConstraintType`] variants against each activity's
//! effective calendar (or project default calendar for project-scoped constraints)
//! and classifies constraints into forward-pass lower bounds, backward-pass upper
//! bounds, ALAP flags, hard-pin checks, and `PreferredTarget` deviations.

use crate::activity::Activity;
use crate::calendar_engine::{
    resolve_project_datetime, CalendarEngineError, CalendarRegistry, CompiledCalendar,
    DateResolutionRole,
};
use crate::constraints::{ConstraintScope, ConstraintStrength, ConstraintType, ScheduleConstraint};
use crate::ids::{ActivityId, ConstraintId};
use crate::schema::ScheduleModel;
use crate::time::{ScheduleDuration, ScheduleTickInstant, ScheduleTimeError, SignedDuration};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Errors raised while resolving or validating schedule constraints.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ConstraintError {
    #[error(transparent)]
    Calendar(#[from] CalendarEngineError),
    #[error(transparent)]
    Time(#[from] ScheduleTimeError),
    #[error(
        "Constraint '{constraint_id}' requires a constraint_date for type {constraint_type:?}"
    )]
    MissingConstraintDate {
        constraint_id: ConstraintId,
        constraint_type: ConstraintType,
    },
    #[error("Constraint '{constraint_id}' references unknown activity '{activity_id}'")]
    UnknownActivity {
        constraint_id: ConstraintId,
        activity_id: ActivityId,
    },
    #[error("Constraint '{constraint_id}' targets non-working instant for strict hard pin")]
    NonWorkingConstraintInstant { constraint_id: ConstraintId },
    #[error("Hard constraint conflict on {scope}: {reason}")]
    HardConstraintConflict {
        constraint_ids: Vec<ConstraintId>,
        scope: String,
        reason: String,
    },
}

/// Resolved per-activity constraint envelope used by Forward and Backward CPM passes.
#[derive(Debug, Clone, Default)]
pub struct ActivityConstraintEnvelope {
    pub constraint_ids: Vec<ConstraintId>,
    pub as_late_as_possible: bool,
    pub hard_es_min: Option<ScheduleTickInstant>,
    pub hard_ef_min: Option<ScheduleTickInstant>,
    pub hard_ls_max: Option<ScheduleTickInstant>,
    pub hard_lf_max: Option<ScheduleTickInstant>,
    pub mandatory_start: Option<(ConstraintId, ScheduleTickInstant)>,
    pub mandatory_finish: Option<(ConstraintId, ScheduleTickInstant)>,
    pub preferred_targets: Vec<ResolvedPreferredConstraint>,
}

/// Resolved `PreferredTarget` constraint kept for post-CPM deviation inspection.
#[derive(Debug, Clone)]
pub struct ResolvedPreferredConstraint {
    pub constraint_id: ConstraintId,
    pub constraint_type: ConstraintType,
    pub target_instant: Option<ScheduleTickInstant>,
}

/// Resolved project-scoped constraint envelope.
#[derive(Debug, Clone, Default)]
pub struct ProjectConstraintEnvelope {
    pub start_min: Option<ScheduleTickInstant>,
    pub finish_min: Option<ScheduleTickInstant>,
    pub finish_max: Option<ScheduleTickInstant>,
    pub mandatory_finish: Option<(ConstraintId, ScheduleTickInstant)>,
    pub preferred_targets: Vec<ResolvedPreferredConstraint>,
}

/// Complete resolved constraint plan for a [`ScheduleModel`].
#[derive(Debug, Clone)]
pub struct ResolvedConstraints {
    pub project: ProjectConstraintEnvelope,
    pub activities: BTreeMap<ActivityId, ActivityConstraintEnvelope>,
}

/// Deviation between a `PreferredTarget` constraint and the computed CPM schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConstraintDeviation {
    pub constraint_id: ConstraintId,
    pub activity_id: Option<ActivityId>,
    pub constraint_type: ConstraintType,
    pub target_instant: Option<ScheduleTickInstant>,
    pub actual_instant: ScheduleTickInstant,
    /// Signed offset `actual_instant - target_instant` in canonical seconds.
    pub deviation_ticks: SignedDuration,
    pub message: String,
}

/// Resolves all constraints in `model` and validates direct intra-activity contradictions.
pub fn resolve_constraints(
    model: &ScheduleModel,
    registry: &CalendarRegistry,
    activity_map: &BTreeMap<ActivityId, &Activity>,
) -> Result<ResolvedConstraints, ConstraintError> {
    let mut activities: BTreeMap<ActivityId, ActivityConstraintEnvelope> = activity_map
        .keys()
        .map(|id| (id.clone(), ActivityConstraintEnvelope::default()))
        .collect();
    let mut project_env = ProjectConstraintEnvelope::default();

    let mut sorted_constraints: Vec<&ScheduleConstraint> = model.constraints.iter().collect();
    sorted_constraints.sort_by(|a, b| a.constraint_id.cmp(&b.constraint_id));

    for constraint in sorted_constraints {
        match &constraint.scope {
            ConstraintScope::Activity(act_id) => {
                let activity =
                    activity_map
                        .get(act_id)
                        .ok_or_else(|| ConstraintError::UnknownActivity {
                            constraint_id: constraint.constraint_id.clone(),
                            activity_id: act_id.clone(),
                        })?;
                let cal = registry.resolve_for_activity(activity)?;
                let env = activities
                    .get_mut(act_id)
                    .expect("activity envelope initialized");
                apply_activity_constraint(constraint, activity, cal, env)?;
            }
            ConstraintScope::Project(_) => {
                apply_project_constraint(model, registry, constraint, &mut project_env)?;
            }
        }
    }

    // Validate compatibility of accumulated hard bounds on each activity.
    for (act_id, env) in &activities {
        let activity = activity_map[act_id];
        let cal = registry.resolve_for_activity(activity)?;
        validate_activity_hard_envelope(act_id, activity, cal, env)?;
    }

    if let (Some(fmin), Some(fmax)) = (project_env.finish_min, project_env.finish_max) {
        if fmin > fmax {
            return Err(ConstraintError::HardConstraintConflict {
                constraint_ids: Vec::new(),
                scope: format!("project '{}'", model.project.project_id),
                reason:
                    "Project hard FinishOnOrAfter/FinishOn exceeds FinishOnOrBefore/MandatoryFinish"
                        .to_string(),
            });
        }
    }

    Ok(ResolvedConstraints {
        project: project_env,
        activities,
    })
}

fn apply_activity_constraint(
    constraint: &ScheduleConstraint,
    activity: &Activity,
    cal: &CompiledCalendar,
    env: &mut ActivityConstraintEnvelope,
) -> Result<(), ConstraintError> {
    env.constraint_ids.push(constraint.constraint_id.clone());
    let is_positive_dur = !activity.original_duration.is_zero();

    if constraint.strength == ConstraintStrength::PreferredTarget {
        let target = resolve_optional_constraint_date(
            constraint,
            Some(cal),
            None,
            DateResolutionRole::StartBoundary,
        )?;
        env.preferred_targets.push(ResolvedPreferredConstraint {
            constraint_id: constraint.constraint_id.clone(),
            constraint_type: constraint.constraint_type,
            target_instant: target,
        });
        return Ok(());
    }

    match constraint.constraint_type {
        ConstraintType::AsSoonAsPossible => Ok(()),
        ConstraintType::AsLateAsPossible => {
            env.as_late_as_possible = true;
            Ok(())
        }
        ConstraintType::StartOn => {
            let role = DateResolutionRole::StrictStartDate;
            let t = require_activity_date(constraint, cal, role)?;
            if is_positive_dur && !cal.is_working_instant(t)? {
                return Err(ConstraintError::NonWorkingConstraintInstant {
                    constraint_id: constraint.constraint_id.clone(),
                });
            }
            update_max(&mut env.hard_es_min, t);
            update_min(&mut env.hard_ls_max, t);
            Ok(())
        }
        ConstraintType::StartOnOrAfter => {
            let t = require_activity_date(constraint, cal, DateResolutionRole::StartBoundary)?;
            update_max(&mut env.hard_es_min, t);
            Ok(())
        }
        ConstraintType::StartOnOrBefore => {
            let t = require_activity_date(constraint, cal, DateResolutionRole::StartUpperBound)?;
            update_min(&mut env.hard_ls_max, t);
            Ok(())
        }
        ConstraintType::FinishOn => {
            let t = require_activity_date(constraint, cal, DateResolutionRole::StrictFinishDate)?;
            if is_positive_dur && !cal.is_working_finish_instant(t)? {
                return Err(ConstraintError::NonWorkingConstraintInstant {
                    constraint_id: constraint.constraint_id.clone(),
                });
            }
            update_max(&mut env.hard_ef_min, t);
            update_min(&mut env.hard_lf_max, t);
            Ok(())
        }
        ConstraintType::FinishOnOrAfter => {
            let t = require_activity_date(constraint, cal, DateResolutionRole::FinishBoundary)?;
            update_max(&mut env.hard_ef_min, t);
            Ok(())
        }
        ConstraintType::FinishOnOrBefore => {
            let t = require_activity_date(constraint, cal, DateResolutionRole::FinishBoundary)?;
            update_min(&mut env.hard_lf_max, t);
            Ok(())
        }
        ConstraintType::MandatoryStart => {
            let t = require_activity_date(constraint, cal, DateResolutionRole::StrictStartDate)?;
            if is_positive_dur && !cal.is_working_instant(t)? {
                return Err(ConstraintError::NonWorkingConstraintInstant {
                    constraint_id: constraint.constraint_id.clone(),
                });
            }
            if let Some((prev_id, prev_t)) = &env.mandatory_start {
                if *prev_t != t {
                    return Err(ConstraintError::HardConstraintConflict {
                        constraint_ids: vec![prev_id.clone(), constraint.constraint_id.clone()],
                        scope: format!("activity '{}'", activity.activity_id),
                        reason: "Conflicting MandatoryStart constraint instants".to_string(),
                    });
                }
            }
            env.mandatory_start = Some((constraint.constraint_id.clone(), t));
            update_max(&mut env.hard_es_min, t);
            update_min(&mut env.hard_ls_max, t);
            Ok(())
        }
        ConstraintType::MandatoryFinish => {
            let t = require_activity_date(constraint, cal, DateResolutionRole::StrictFinishDate)?;
            if is_positive_dur && !cal.is_working_finish_instant(t)? {
                return Err(ConstraintError::NonWorkingConstraintInstant {
                    constraint_id: constraint.constraint_id.clone(),
                });
            }
            if let Some((prev_id, prev_t)) = &env.mandatory_finish {
                if *prev_t != t {
                    return Err(ConstraintError::HardConstraintConflict {
                        constraint_ids: vec![prev_id.clone(), constraint.constraint_id.clone()],
                        scope: format!("activity '{}'", activity.activity_id),
                        reason: "Conflicting MandatoryFinish constraint instants".to_string(),
                    });
                }
            }
            env.mandatory_finish = Some((constraint.constraint_id.clone(), t));
            update_max(&mut env.hard_ef_min, t);
            update_min(&mut env.hard_lf_max, t);
            Ok(())
        }
    }
}

fn apply_project_constraint(
    model: &ScheduleModel,
    registry: &CalendarRegistry,
    constraint: &ScheduleConstraint,
    env: &mut ProjectConstraintEnvelope,
) -> Result<(), ConstraintError> {
    let cal = registry.default_calendar();
    let project_tz = model.project.time_zone.as_ref();

    if constraint.strength == ConstraintStrength::PreferredTarget {
        let role = match constraint.constraint_type {
            ConstraintType::FinishOn
            | ConstraintType::FinishOnOrAfter
            | ConstraintType::FinishOnOrBefore
            | ConstraintType::MandatoryFinish => DateResolutionRole::FinishBoundary,
            _ => DateResolutionRole::StartBoundary,
        };
        let target = resolve_optional_constraint_date(constraint, cal, project_tz, role)?;
        env.preferred_targets.push(ResolvedPreferredConstraint {
            constraint_id: constraint.constraint_id.clone(),
            constraint_type: constraint.constraint_type,
            target_instant: target,
        });
        return Ok(());
    }

    match constraint.constraint_type {
        ConstraintType::AsSoonAsPossible | ConstraintType::AsLateAsPossible => Ok(()),
        ConstraintType::StartOn
        | ConstraintType::StartOnOrAfter
        | ConstraintType::MandatoryStart => {
            let dt = constraint.constraint_date.as_ref().ok_or_else(|| {
                ConstraintError::MissingConstraintDate {
                    constraint_id: constraint.constraint_id.clone(),
                    constraint_type: constraint.constraint_type,
                }
            })?;
            let t = resolve_project_datetime(
                dt,
                cal,
                project_tz,
                DateResolutionRole::StartBoundary,
                "project constraint",
            )?;
            update_max(&mut env.start_min, t);
            Ok(())
        }
        ConstraintType::StartOnOrBefore => Ok(()),
        ConstraintType::FinishOnOrAfter => {
            let dt = constraint.constraint_date.as_ref().ok_or_else(|| {
                ConstraintError::MissingConstraintDate {
                    constraint_id: constraint.constraint_id.clone(),
                    constraint_type: constraint.constraint_type,
                }
            })?;
            let t = resolve_project_datetime(
                dt,
                cal,
                project_tz,
                DateResolutionRole::FinishBoundary,
                "project constraint",
            )?;
            update_max(&mut env.finish_min, t);
            Ok(())
        }
        ConstraintType::FinishOnOrBefore => {
            let dt = constraint.constraint_date.as_ref().ok_or_else(|| {
                ConstraintError::MissingConstraintDate {
                    constraint_id: constraint.constraint_id.clone(),
                    constraint_type: constraint.constraint_type,
                }
            })?;
            let t = resolve_project_datetime(
                dt,
                cal,
                project_tz,
                DateResolutionRole::FinishBoundary,
                "project constraint",
            )?;
            update_min(&mut env.finish_max, t);
            Ok(())
        }
        ConstraintType::FinishOn | ConstraintType::MandatoryFinish => {
            let dt = constraint.constraint_date.as_ref().ok_or_else(|| {
                ConstraintError::MissingConstraintDate {
                    constraint_id: constraint.constraint_id.clone(),
                    constraint_type: constraint.constraint_type,
                }
            })?;
            let t = resolve_project_datetime(
                dt,
                cal,
                project_tz,
                DateResolutionRole::FinishBoundary,
                "project constraint",
            )?;
            if constraint.constraint_type == ConstraintType::MandatoryFinish {
                env.mandatory_finish = Some((constraint.constraint_id.clone(), t));
            }
            update_max(&mut env.finish_min, t);
            update_min(&mut env.finish_max, t);
            Ok(())
        }
    }
}

fn validate_activity_hard_envelope(
    act_id: &ActivityId,
    activity: &Activity,
    cal: &CompiledCalendar,
    env: &ActivityConstraintEnvelope,
) -> Result<(), ConstraintError> {
    let dur = activity.original_duration;

    if let (Some(es_min), Some(ls_max)) = (env.hard_es_min, env.hard_ls_max) {
        if es_min > ls_max {
            return Err(ConstraintError::HardConstraintConflict {
                constraint_ids: env.constraint_ids.clone(),
                scope: format!("activity '{}'", act_id),
                reason: "Hard start lower bound exceeds hard start upper bound".to_string(),
            });
        }
    }

    if let (Some(ef_min), Some(lf_max)) = (env.hard_ef_min, env.hard_lf_max) {
        if ef_min > lf_max {
            return Err(ConstraintError::HardConstraintConflict {
                constraint_ids: env.constraint_ids.clone(),
                scope: format!("activity '{}'", act_id),
                reason: "Hard finish lower bound exceeds hard finish upper bound".to_string(),
            });
        }
    }

    // Check simultaneous start+finish pin compatibility against activity duration.
    let implied_start_min = match (env.hard_es_min, env.hard_ef_min) {
        (Some(es), Some(ef)) => {
            let ef_start = implied_start_from_finish(cal, ef, dur)?;
            Some(es.max(ef_start))
        }
        (Some(es), None) => Some(es),
        (None, Some(ef)) => Some(implied_start_from_finish(cal, ef, dur)?),
        (None, None) => None,
    };

    if let (Some(s_min), Some(ls_max)) = (implied_start_min, env.hard_ls_max) {
        if s_min > ls_max {
            return Err(ConstraintError::HardConstraintConflict {
                constraint_ids: env.constraint_ids.clone(),
                scope: format!("activity '{}'", act_id),
                reason: "Minimum constrained start exceeds maximum constrained start".to_string(),
            });
        }
    }

    if let (Some(s_min), Some(lf_max)) = (implied_start_min, env.hard_lf_max) {
        let min_finish = cal.add_working_duration(s_min, dur)?;
        if min_finish > lf_max {
            return Err(ConstraintError::HardConstraintConflict {
                constraint_ids: env.constraint_ids.clone(),
                scope: format!("activity '{}'", act_id),
                reason: "Constrained minimum finish exceeds constrained maximum finish".to_string(),
            });
        }
    }

    if let (Some((ms_id, ms_t)), Some((mf_id, mf_t))) =
        (&env.mandatory_start, &env.mandatory_finish)
    {
        let expected_finish = cal.add_working_duration(*ms_t, dur)?;
        if expected_finish != *mf_t {
            return Err(ConstraintError::HardConstraintConflict {
                constraint_ids: vec![ms_id.clone(), mf_id.clone()],
                scope: format!("activity '{}'", act_id),
                reason:
                    "MandatoryStart and MandatoryFinish are incompatible with activity duration"
                        .to_string(),
            });
        }
    }

    Ok(())
}

/// Evaluates all `PreferredTarget` constraint deviations against finalized CPM dates.
pub fn collect_preferred_deviations(
    resolved: &ResolvedConstraints,
    dates: &BTreeMap<ActivityId, (ScheduleTickInstant, ScheduleTickInstant)>,
    project_start: ScheduleTickInstant,
    project_finish: ScheduleTickInstant,
) -> Vec<ConstraintDeviation> {
    let mut deviations = Vec::new();

    for pref in &resolved.project.preferred_targets {
        if let Some(target) = pref.target_instant {
            let actual = match pref.constraint_type {
                ConstraintType::StartOn
                | ConstraintType::StartOnOrAfter
                | ConstraintType::StartOnOrBefore
                | ConstraintType::MandatoryStart => project_start,
                _ => project_finish,
            };
            if let Some(msg) = check_deviation(pref.constraint_type, target, actual) {
                deviations.push(ConstraintDeviation {
                    constraint_id: pref.constraint_id.clone(),
                    activity_id: None,
                    constraint_type: pref.constraint_type,
                    target_instant: Some(target),
                    actual_instant: actual,
                    deviation_ticks: SignedDuration::from_seconds(
                        actual.ticks().saturating_sub(target.ticks()),
                    ),
                    message: msg,
                });
            }
        }
    }

    for (act_id, env) in &resolved.activities {
        let Some(&(es, ef)) = dates.get(act_id) else {
            continue;
        };
        for pref in &env.preferred_targets {
            if let Some(target) = pref.target_instant {
                let actual = match pref.constraint_type {
                    ConstraintType::StartOn
                    | ConstraintType::StartOnOrAfter
                    | ConstraintType::StartOnOrBefore
                    | ConstraintType::MandatoryStart => es,
                    _ => ef,
                };
                if let Some(msg) = check_deviation(pref.constraint_type, target, actual) {
                    deviations.push(ConstraintDeviation {
                        constraint_id: pref.constraint_id.clone(),
                        activity_id: Some(act_id.clone()),
                        constraint_type: pref.constraint_type,
                        target_instant: Some(target),
                        actual_instant: actual,
                        deviation_ticks: SignedDuration::from_seconds(
                            actual.ticks().saturating_sub(target.ticks()),
                        ),
                        message: msg,
                    });
                }
            }
        }
    }

    deviations
}

fn check_deviation(
    kind: ConstraintType,
    target: ScheduleTickInstant,
    actual: ScheduleTickInstant,
) -> Option<String> {
    let violated = match kind {
        ConstraintType::StartOn
        | ConstraintType::FinishOn
        | ConstraintType::MandatoryStart
        | ConstraintType::MandatoryFinish => actual != target,
        ConstraintType::StartOnOrAfter | ConstraintType::FinishOnOrAfter => actual < target,
        ConstraintType::StartOnOrBefore | ConstraintType::FinishOnOrBefore => actual > target,
        ConstraintType::AsSoonAsPossible | ConstraintType::AsLateAsPossible => false,
    };
    if violated {
        Some(format!(
            "Preferred target {:?} at tick {} deviated to tick {}",
            kind,
            target.ticks(),
            actual.ticks()
        ))
    } else {
        None
    }
}

fn require_activity_date(
    constraint: &ScheduleConstraint,
    cal: &CompiledCalendar,
    role: DateResolutionRole,
) -> Result<ScheduleTickInstant, ConstraintError> {
    let dt = constraint.constraint_date.as_ref().ok_or_else(|| {
        ConstraintError::MissingConstraintDate {
            constraint_id: constraint.constraint_id.clone(),
            constraint_type: constraint.constraint_type,
        }
    })?;
    Ok(cal.resolve_schedule_date_time(dt, role, "activity constraint")?)
}

fn resolve_optional_constraint_date(
    constraint: &ScheduleConstraint,
    cal: Option<&CompiledCalendar>,
    project_tz: Option<&crate::time::TimeZoneId>,
    role: DateResolutionRole,
) -> Result<Option<ScheduleTickInstant>, ConstraintError> {
    let Some(dt) = &constraint.constraint_date else {
        return Ok(None);
    };
    Ok(Some(resolve_project_datetime(
        dt,
        cal,
        project_tz,
        role,
        "preferred constraint",
    )?))
}

fn implied_start_from_finish(
    cal: &CompiledCalendar,
    finish: ScheduleTickInstant,
    dur: ScheduleDuration,
) -> Result<ScheduleTickInstant, ConstraintError> {
    if dur.is_zero() {
        return Ok(finish);
    }
    let aligned_finish = cal.previous_working_finish_instant(finish)?;
    Ok(cal.subtract_working_duration(aligned_finish, dur)?)
}

fn update_max(slot: &mut Option<ScheduleTickInstant>, val: ScheduleTickInstant) {
    *slot = Some(slot.map_or(val, |cur| cur.max(val)));
}

fn update_min(slot: &mut Option<ScheduleTickInstant>, val: ScheduleTickInstant) {
    *slot = Some(slot.map_or(val, |cur| cur.min(val)));
}
