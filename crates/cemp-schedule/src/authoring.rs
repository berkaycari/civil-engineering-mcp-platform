//! P6-H9: Project/WBS/activity authoring, scoped codes, UDFs, weighted steps,
//! duration types, controlled bulk changes, deterministic Global Change,
//! Reflection-style three-way merge, and P6-compatible XLSX lane preview.

use crate::activity::{
    Activity, ActivityStatus, ActivityType, PercentComplete, PercentCompleteType,
};
use crate::cost::{CostAmount, CurrencyCode, ExactDecimal, Money};
use crate::dependency::{Dependency, LagCalendarBasis, RelationshipType};
use crate::ids::{ActivityId, CalendarId, DependencyId, ProjectId, WbsId};
use crate::project::{Project, ScheduleMode};
use crate::schema::ExtensionMap;
use crate::time::{ScheduleDateTime, ScheduleDuration, SECONDS_PER_HOUR};
use crate::wbs::WbsElement;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

pub const AUTHORING_SCHEMA_VERSION: &str = "cemp.schedule.authoring.v1";

#[derive(Debug, Error)]
pub enum AuthoringError {
    #[error("duplicate identifier `{id}`")]
    DuplicateId { id: String },
    #[error("missing target `{id}`")]
    MissingTarget { id: String },
    #[error("prohibited global change field `{field}`")]
    ProhibitedField { field: String },
    #[error("global change impact ({impact_rows}) exceeds max_rows ({max_rows})")]
    ImpactLimitExceeded { impact_rows: usize, max_rows: usize },
    #[error("stale source hash: expected `{expected}`, got `{actual}`")]
    StaleSourceHash { expected: String, actual: String },
    #[error("invalid authoring input: {0}")]
    InvalidInput(String),
    #[error("serialization error: {0}")]
    Serialization(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum P6DurationType {
    FixedUnits,
    FixedUnitsPerTime,
    FixedDurationAndUnits,
    FixedDurationAndUnitsPerTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CodeScope {
    Project,
    Resource,
    Activity,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ScopedCodeEntry {
    pub scope: CodeScope,
    pub code_type: String,
    pub code_value: String,
    pub target_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hierarchy_path: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum TypedUdfValue {
    Text(String),
    Integer(i64),
    Decimal(ExactDecimal),
    Date(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UdfAssignment {
    pub scope: CodeScope,
    pub udf_name: String,
    pub target_id: String,
    pub value: TypedUdfValue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityStep {
    pub step_id: String,
    pub activity_id: String,
    pub order: u32,
    pub name: String,
    pub weight: ExactDecimal,
    pub completed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StepTemplate {
    pub template_id: String,
    pub name: String,
    pub step_names_and_weights: Vec<(String, ExactDecimal)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StepProgressImpactPreview {
    pub activity_id: String,
    pub previous_weighted_percent: ExactDecimal,
    pub proposed_weighted_percent: ExactDecimal,
    pub total_weight: ExactDecimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityNote {
    pub note_id: String,
    pub activity_id: String,
    pub topic: String,
    pub order: u32,
    pub body: String,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AuthoringModelState {
    pub schema_version: String,
    pub project: Project,
    pub wbs: Vec<WbsElement>,
    pub activities: Vec<Activity>,
    pub dependencies: Vec<Dependency>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub duration_types: BTreeMap<String, P6DurationType>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scoped_codes: Vec<ScopedCodeEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub udfs: Vec<UdfAssignment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ActivityStep>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<ActivityNote>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported_modes_metadata: Vec<String>,
    pub state_sha256: String,
}

impl AuthoringModelState {
    pub fn recompute_hash(&mut self) -> Result<(), AuthoringError> {
        let mut clone = self.clone();
        clone.state_sha256.clear();
        let bytes =
            serde_json::to_vec(&clone).map_err(|e| AuthoringError::Serialization(e.to_string()))?;
        self.state_sha256 = hex::encode(Sha256::digest(bytes));
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TemplateActivitySeed {
    pub template_activity_id: String,
    pub activity_code: String,
    pub name: String,
    pub wbs_code: Option<String>,
    pub activity_type: ActivityType,
    pub duration_type: P6DurationType,
    pub original_duration_hours: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TemplateDependencySeed {
    pub predecessor_template_id: String,
    pub successor_template_id: String,
    pub relationship_type: RelationshipType,
    pub lag_hours: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SanitizedProjectTemplate {
    pub template_id: String,
    pub template_name: String,
    pub default_calendar_id: String,
    pub base_currency: String,
    pub wbs_codes_and_names: Vec<(String, String, Option<String>)>,
    pub activities: Vec<TemplateActivitySeed>,
    pub dependencies: Vec<TemplateDependencySeed>,
}

/// Creates a deterministic `AuthoringModelState` from a sanitized project template.
pub fn create_project_from_template(
    new_project_id: &str,
    project_code: &str,
    project_name: &str,
    project_start: Option<ScheduleDateTime>,
    template: &SanitizedProjectTemplate,
) -> Result<AuthoringModelState, AuthoringError> {
    let pid =
        ProjectId::new(new_project_id).map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;
    let cal_id = CalendarId::new(&template.default_calendar_id)
        .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;
    let currency = CurrencyCode::new(&template.base_currency)
        .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;

    let project = Project {
        project_id: pid.clone(),
        project_code: project_code.to_string(),
        name: project_name.to_string(),
        description: Some(format!("Created from template {}", template.template_id)),
        project_start,
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: Some(cal_id.clone()),
        base_currency: currency.clone(),
        time_zone: None,
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: ExtensionMap::default(),
    };

    let mut wbs = Vec::new();
    let mut wbs_id_by_code = BTreeMap::new();
    for (idx, (code, name, parent_code)) in template.wbs_codes_and_names.iter().enumerate() {
        let wid = WbsId::new(format!("{new_project_id}-WBS-{}", idx + 1))
            .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;
        let parent_wbs_id = parent_code
            .as_deref()
            .and_then(|pc| wbs_id_by_code.get(pc).cloned());
        wbs_id_by_code.insert(code.clone(), wid.clone());
        wbs.push(WbsElement {
            wbs_id: wid,
            project_id: pid.clone(),
            wbs_code: code.clone(),
            name: name.clone(),
            parent_wbs_id,
            display_order: (idx + 1) as u32,
            description: None,
            adapter_extensions: ExtensionMap::default(),
        });
    }

    let mut activities = Vec::new();
    let mut duration_types = BTreeMap::new();
    let mut act_id_map = BTreeMap::new();
    let mut seen_ids = BTreeSet::new();
    for seed in &template.activities {
        let new_aid_str = format!("{new_project_id}-{}", seed.template_activity_id);
        if !seen_ids.insert(new_aid_str.clone()) {
            return Err(AuthoringError::DuplicateId { id: new_aid_str });
        }
        let aid = ActivityId::new(&new_aid_str)
            .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;
        let dur = ScheduleDuration::from_hours(seed.original_duration_hours)
            .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;
        let wbs_id = seed
            .wbs_code
            .as_deref()
            .and_then(|wc| wbs_id_by_code.get(wc).cloned());
        act_id_map.insert(seed.template_activity_id.clone(), aid.clone());
        duration_types.insert(new_aid_str, seed.duration_type);
        activities.push(Activity {
            activity_id: aid,
            project_id: pid.clone(),
            activity_code: seed.activity_code.clone(),
            name: seed.name.clone(),
            description: None,
            wbs_id,
            activity_type: seed.activity_type,
            original_duration: dur,
            remaining_duration: Some(dur),
            actual_duration: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: CostAmount::known(Money::zero(currency.clone())),
            actual_cost: CostAmount::known_zero(currency.clone()),
            remaining_cost: CostAmount::known_zero(currency.clone()),
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: ExtensionMap::default(),
        });
    }

    let mut dependencies = Vec::new();
    for (idx, dep) in template.dependencies.iter().enumerate() {
        let pred = act_id_map
            .get(&dep.predecessor_template_id)
            .ok_or_else(|| AuthoringError::MissingTarget {
                id: dep.predecessor_template_id.clone(),
            })?;
        let succ = act_id_map.get(&dep.successor_template_id).ok_or_else(|| {
            AuthoringError::MissingTarget {
                id: dep.successor_template_id.clone(),
            }
        })?;
        let lag = crate::time::SignedDuration::from_hours(dep.lag_hours)
            .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;
        dependencies.push(Dependency {
            dependency_id: DependencyId::new(format!("{new_project_id}-DEP-{}", idx + 1))
                .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?,
            project_id: pid.clone(),
            predecessor_activity_id: pred.clone(),
            successor_activity_id: succ.clone(),
            relationship_type: dep.relationship_type,
            lag,
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: ExtensionMap::default(),
        });
    }

    let mut state = AuthoringModelState {
        schema_version: AUTHORING_SCHEMA_VERSION.to_string(),
        project,
        wbs,
        activities,
        dependencies,
        duration_types,
        scoped_codes: Vec::new(),
        udfs: Vec::new(),
        steps: Vec::new(),
        notes: Vec::new(),
        unsupported_modes_metadata: Vec::new(),
        state_sha256: String::new(),
    };
    state.recompute_hash()?;
    Ok(state)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduleObjectPage<T> {
    pub total_count: usize,
    pub offset: usize,
    pub limit: usize,
    pub items: Vec<T>,
}

/// Paged, filtered query over activities in an authoring model.
pub fn query_activities_paged(
    state: &AuthoringModelState,
    wbs_id_filter: Option<&str>,
    text_filter: Option<&str>,
    offset: usize,
    limit: usize,
) -> ScheduleObjectPage<Activity> {
    let needle = text_filter.map(|s| s.to_ascii_lowercase());
    let filtered: Vec<Activity> = state
        .activities
        .iter()
        .filter(|a| {
            wbs_id_filter.is_none_or(|wid| a.wbs_id.as_ref().is_some_and(|w| w.as_str() == wid))
        })
        .filter(|a| {
            needle.as_ref().is_none_or(|n| {
                a.activity_code.to_ascii_lowercase().contains(n)
                    || a.name.to_ascii_lowercase().contains(n)
            })
        })
        .cloned()
        .collect();
    let total_count = filtered.len();
    let items = filtered.into_iter().skip(offset).take(limit).collect();
    ScheduleObjectPage {
        total_count,
        offset,
        limit,
        items,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WbsCopyOutcome {
    pub updated_state: AuthoringModelState,
    pub id_mappings: BTreeMap<String, String>,
}

/// Copies a WBS subtree and its activities into `target_parent_wbs_id` with deterministic IDs.
pub fn copy_wbs_subtree(
    state: &AuthoringModelState,
    source_wbs_id: &str,
    target_parent_wbs_id: Option<&str>,
    id_prefix: &str,
) -> Result<WbsCopyOutcome, AuthoringError> {
    let mut subtree_ids = BTreeSet::new();
    subtree_ids.insert(source_wbs_id.to_string());
    let mut changed = true;
    while changed {
        changed = false;
        for w in &state.wbs {
            if let Some(pid) = &w.parent_wbs_id {
                if subtree_ids.contains(pid.as_str())
                    && subtree_ids.insert(w.wbs_id.as_str().to_string())
                {
                    changed = true;
                }
            }
        }
    }
    if !state.wbs.iter().any(|w| w.wbs_id.as_str() == source_wbs_id) {
        return Err(AuthoringError::MissingTarget {
            id: source_wbs_id.to_string(),
        });
    }

    let mut next = state.clone();
    let mut id_mappings = BTreeMap::new();
    for w in &state.wbs {
        if subtree_ids.contains(w.wbs_id.as_str()) {
            let new_id_str = format!("{id_prefix}-{}", w.wbs_id.as_str());
            if next.wbs.iter().any(|x| x.wbs_id.as_str() == new_id_str) {
                return Err(AuthoringError::DuplicateId { id: new_id_str });
            }
            id_mappings.insert(w.wbs_id.as_str().to_string(), new_id_str);
        }
    }

    for w in &state.wbs {
        if subtree_ids.contains(w.wbs_id.as_str()) {
            let new_wid = WbsId::new(id_mappings[w.wbs_id.as_str()].clone())
                .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;
            let new_parent = if w.wbs_id.as_str() == source_wbs_id {
                target_parent_wbs_id
                    .map(WbsId::new)
                    .transpose()
                    .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?
            } else {
                w.parent_wbs_id
                    .as_ref()
                    .and_then(|p| id_mappings.get(p.as_str()))
                    .map(WbsId::new)
                    .transpose()
                    .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?
            };
            let mut copied = w.clone();
            copied.wbs_id = new_wid;
            copied.parent_wbs_id = new_parent;
            copied.wbs_code = format!("{id_prefix}-{}", w.wbs_code);
            next.wbs.push(copied);
        }
    }

    for act in &state.activities {
        if let Some(wid) = &act.wbs_id {
            if let Some(mapped_wbs) = id_mappings.get(wid.as_str()).cloned() {
                let new_aid_str = format!("{id_prefix}-{}", act.activity_id.as_str());
                if next
                    .activities
                    .iter()
                    .any(|x| x.activity_id.as_str() == new_aid_str)
                {
                    return Err(AuthoringError::DuplicateId { id: new_aid_str });
                }
                id_mappings.insert(act.activity_id.as_str().to_string(), new_aid_str.clone());
                let mut copied = act.clone();
                copied.activity_id = ActivityId::new(&new_aid_str)
                    .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;
                copied.activity_code = format!("{id_prefix}-{}", act.activity_code);
                copied.wbs_id = Some(
                    WbsId::new(mapped_wbs)
                        .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?,
                );
                if let Some(dt) = state.duration_types.get(act.activity_id.as_str()) {
                    next.duration_types.insert(new_aid_str, *dt);
                }
                next.activities.push(copied);
            }
        }
    }

    next.recompute_hash()?;
    Ok(WbsCopyOutcome {
        updated_state: next,
        id_mappings,
    })
}

/// Previews the weighted percent-complete impact of changing an activity's steps.
pub fn preview_step_progress_impact(
    current_steps: &[ActivityStep],
    proposed_steps: &[ActivityStep],
    activity_id: &str,
) -> StepProgressImpactPreview {
    let calc = |steps: &[ActivityStep]| -> (ExactDecimal, ExactDecimal) {
        let relevant: Vec<&ActivityStep> = steps
            .iter()
            .filter(|s| s.activity_id == activity_id)
            .collect();
        let mut total_w = 0_i128;
        let mut done_w = 0_i128;
        for s in relevant {
            let w = s.weight.mantissa();
            total_w += w;
            if s.completed {
                done_w += w;
            }
        }
        if total_w <= 0 {
            return (ExactDecimal::ZERO, ExactDecimal::ZERO);
        }
        let pct =
            ExactDecimal::from_scaled((done_w * 10_000) / total_w, 2).unwrap_or(ExactDecimal::ZERO);
        (pct, ExactDecimal::from_i64(total_w as i64))
    };
    let (prev_pct, _) = calc(current_steps);
    let (prop_pct, total_weight) = calc(proposed_steps);
    StepProgressImpactPreview {
        activity_id: activity_id.to_string(),
        previous_weighted_percent: prev_pct,
        proposed_weighted_percent: prop_pct,
        total_weight,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BulkAuthoringOp {
    ReviseActivityName {
        activity_id: String,
        new_name: String,
    },
    AssignActivityCalendar {
        activity_id: String,
        calendar_id: String,
    },
    SetDurationType {
        activity_id: String,
        duration_type: P6DurationType,
    },
    DeleteActivity {
        activity_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BulkAuthoringPreview {
    pub source_sha256: String,
    pub affected_activity_ids: Vec<String>,
    pub op_count: usize,
    pub preview_sha256: String,
}

pub fn preview_bulk_authoring(
    state: &AuthoringModelState,
    ops: &[BulkAuthoringOp],
) -> Result<BulkAuthoringPreview, AuthoringError> {
    let existing: BTreeSet<&str> = state
        .activities
        .iter()
        .map(|a| a.activity_id.as_str())
        .collect();
    let mut affected = BTreeSet::new();
    for op in ops {
        let aid = match op {
            BulkAuthoringOp::ReviseActivityName { activity_id, .. }
            | BulkAuthoringOp::AssignActivityCalendar { activity_id, .. }
            | BulkAuthoringOp::SetDurationType { activity_id, .. }
            | BulkAuthoringOp::DeleteActivity { activity_id } => activity_id.as_str(),
        };
        if !existing.contains(aid) {
            return Err(AuthoringError::MissingTarget {
                id: aid.to_string(),
            });
        }
        affected.insert(aid.to_string());
    }
    let payload = serde_json::to_vec(&(&state.state_sha256, ops))
        .map_err(|e| AuthoringError::Serialization(e.to_string()))?;
    Ok(BulkAuthoringPreview {
        source_sha256: state.state_sha256.clone(),
        affected_activity_ids: affected.into_iter().collect(),
        op_count: ops.len(),
        preview_sha256: hex::encode(Sha256::digest(payload)),
    })
}

pub fn apply_bulk_authoring(
    state: &AuthoringModelState,
    preview: &BulkAuthoringPreview,
    ops: &[BulkAuthoringOp],
) -> Result<AuthoringModelState, AuthoringError> {
    if preview.source_sha256 != state.state_sha256 {
        return Err(AuthoringError::StaleSourceHash {
            expected: state.state_sha256.clone(),
            actual: preview.source_sha256.clone(),
        });
    }
    let mut next = state.clone();
    for op in ops {
        match op {
            BulkAuthoringOp::ReviseActivityName {
                activity_id,
                new_name,
            } => {
                if let Some(a) = next
                    .activities
                    .iter_mut()
                    .find(|x| x.activity_id.as_str() == activity_id)
                {
                    a.name = new_name.clone();
                }
            }
            BulkAuthoringOp::AssignActivityCalendar {
                activity_id,
                calendar_id,
            } => {
                let cal = CalendarId::new(calendar_id)
                    .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;
                if let Some(a) = next
                    .activities
                    .iter_mut()
                    .find(|x| x.activity_id.as_str() == activity_id)
                {
                    a.calendar_id = Some(cal);
                }
            }
            BulkAuthoringOp::SetDurationType {
                activity_id,
                duration_type,
            } => {
                next.duration_types
                    .insert(activity_id.clone(), *duration_type);
            }
            BulkAuthoringOp::DeleteActivity { activity_id } => {
                next.activities
                    .retain(|x| x.activity_id.as_str() != activity_id);
                next.dependencies.retain(|d| {
                    d.predecessor_activity_id.as_str() != activity_id
                        && d.successor_activity_id.as_str() != activity_id
                });
                next.duration_types.remove(activity_id);
            }
        }
    }
    next.recompute_hash()?;
    Ok(next)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GlobalChangeCondition {
    All,
    StatusEquals { status: ActivityStatus },
    OriginalDurationAtLeastHours { hours: i64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GlobalChangeAssignment {
    SetField { field: String, value: String },
    ScaleOriginalDurationPercent { percent: i64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GlobalChangeRule {
    pub rule_name: String,
    pub conditions: Vec<GlobalChangeCondition>,
    pub assignments: Vec<GlobalChangeAssignment>,
    pub max_rows: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GlobalChangePreview {
    pub rule_name: String,
    pub source_sha256: String,
    pub matched_activity_ids: Vec<String>,
    pub preview_sha256: String,
}

const ALLOWLISTED_GLOBAL_FIELDS: &[&str] = &["name", "calendar_id", "activity_code"];

fn validate_global_rule(rule: &GlobalChangeRule) -> Result<(), AuthoringError> {
    for a in &rule.assignments {
        if let GlobalChangeAssignment::SetField { field, .. } = a {
            if !ALLOWLISTED_GLOBAL_FIELDS.contains(&field.as_str()) {
                return Err(AuthoringError::ProhibitedField {
                    field: field.clone(),
                });
            }
        }
    }
    Ok(())
}

fn matches_global_conditions(act: &Activity, conds: &[GlobalChangeCondition]) -> bool {
    conds.iter().all(|c| match c {
        GlobalChangeCondition::All => true,
        GlobalChangeCondition::StatusEquals { status } => act.status == *status,
        GlobalChangeCondition::OriginalDurationAtLeastHours { hours } => {
            act.original_duration.ticks() / SECONDS_PER_HOUR >= *hours
        }
    })
}

pub fn preview_global_change(
    state: &AuthoringModelState,
    rule: &GlobalChangeRule,
) -> Result<GlobalChangePreview, AuthoringError> {
    validate_global_rule(rule)?;
    let matched: Vec<String> = state
        .activities
        .iter()
        .filter(|a| matches_global_conditions(a, &rule.conditions))
        .map(|a| a.activity_id.as_str().to_string())
        .collect();
    if matched.len() > rule.max_rows {
        return Err(AuthoringError::ImpactLimitExceeded {
            impact_rows: matched.len(),
            max_rows: rule.max_rows,
        });
    }
    let payload = serde_json::to_vec(&(&state.state_sha256, rule, &matched))
        .map_err(|e| AuthoringError::Serialization(e.to_string()))?;
    Ok(GlobalChangePreview {
        rule_name: rule.rule_name.clone(),
        source_sha256: state.state_sha256.clone(),
        matched_activity_ids: matched,
        preview_sha256: hex::encode(Sha256::digest(payload)),
    })
}

pub fn apply_global_change(
    state: &AuthoringModelState,
    preview: &GlobalChangePreview,
    rule: &GlobalChangeRule,
) -> Result<AuthoringModelState, AuthoringError> {
    if preview.source_sha256 != state.state_sha256 {
        return Err(AuthoringError::StaleSourceHash {
            expected: state.state_sha256.clone(),
            actual: preview.source_sha256.clone(),
        });
    }
    validate_global_rule(rule)?;
    let matched_set: BTreeSet<&str> = preview
        .matched_activity_ids
        .iter()
        .map(String::as_str)
        .collect();
    let mut next = state.clone();
    for act in &mut next.activities {
        if !matched_set.contains(act.activity_id.as_str()) {
            continue;
        }
        for assign in &rule.assignments {
            match assign {
                GlobalChangeAssignment::SetField { field, value } => match field.as_str() {
                    "name" => act.name = value.clone(),
                    "activity_code" => act.activity_code = value.clone(),
                    "calendar_id" => {
                        act.calendar_id = Some(
                            CalendarId::new(value)
                                .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?,
                        );
                    }
                    _ => {}
                },
                GlobalChangeAssignment::ScaleOriginalDurationPercent { percent } => {
                    let old_h = act.original_duration.ticks() / SECONDS_PER_HOUR;
                    let new_h = (old_h * *percent) / 100;
                    let dur = ScheduleDuration::from_hours(new_h)
                        .map_err(|e| AuthoringError::InvalidInput(e.to_string()))?;
                    act.original_duration = dur;
                    act.remaining_duration = Some(dur);
                }
            }
        }
    }
    next.recompute_hash()?;
    Ok(next)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MergeConflict {
    pub activity_id: String,
    pub field: String,
    pub base_value: String,
    pub source_value: String,
    pub proposed_value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReflectionMergeResult {
    pub merged_state: AuthoringModelState,
    pub conflicts: Vec<MergeConflict>,
    pub merge_provenance: String,
}

/// Performs Reflection-style three-way merge between `base`, `source`, and `proposed`.
pub fn three_way_merge_reflection(
    base: &AuthoringModelState,
    source: &AuthoringModelState,
    proposed: &AuthoringModelState,
) -> Result<ReflectionMergeResult, AuthoringError> {
    let base_map: BTreeMap<&str, &Activity> = base
        .activities
        .iter()
        .map(|a| (a.activity_id.as_str(), a))
        .collect();
    let src_map: BTreeMap<&str, &Activity> = source
        .activities
        .iter()
        .map(|a| (a.activity_id.as_str(), a))
        .collect();
    let prop_map: BTreeMap<&str, &Activity> = proposed
        .activities
        .iter()
        .map(|a| (a.activity_id.as_str(), a))
        .collect();

    let mut merged = source.clone();
    let mut conflicts = Vec::new();

    for m_act in &mut merged.activities {
        let id = m_act.activity_id.as_str();
        let (Some(b), Some(s), Some(p)) = (base_map.get(id), src_map.get(id), prop_map.get(id))
        else {
            continue;
        };

        if b.name != p.name {
            if b.name == s.name {
                m_act.name = p.name.clone();
            } else if s.name != p.name {
                conflicts.push(MergeConflict {
                    activity_id: id.to_string(),
                    field: "name".to_string(),
                    base_value: b.name.clone(),
                    source_value: s.name.clone(),
                    proposed_value: p.name.clone(),
                });
            }
        }

        if b.original_duration != p.original_duration {
            if b.original_duration == s.original_duration {
                m_act.original_duration = p.original_duration;
                m_act.remaining_duration = p.remaining_duration;
            } else if s.original_duration != p.original_duration {
                conflicts.push(MergeConflict {
                    activity_id: id.to_string(),
                    field: "original_duration".to_string(),
                    base_value: format!("{}h", b.original_duration.ticks() / SECONDS_PER_HOUR),
                    source_value: format!("{}h", s.original_duration.ticks() / SECONDS_PER_HOUR),
                    proposed_value: format!("{}h", p.original_duration.ticks() / SECONDS_PER_HOUR),
                });
            }
        }
    }

    // Add newly proposed activities absent from base and source.
    for p_act in &proposed.activities {
        let id = p_act.activity_id.as_str();
        if !base_map.contains_key(id) && !src_map.contains_key(id) {
            merged.activities.push(p_act.clone());
        }
    }

    merged.recompute_hash()?;
    Ok(ReflectionMergeResult {
        merged_state: merged,
        conflicts,
        merge_provenance: format!(
            "base={} source={} proposed={}",
            base.state_sha256, source.state_sha256, proposed.state_sha256
        ),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum P6XlsxSubjectArea {
    Task,
    TaskPred,
    TaskRsrc,
    Wbs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum P6XlsxRowAction {
    Add,
    Change,
    Delete,
    Unchanged,
    RejectedNonUpdateable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct P6XlsxRowPreview {
    pub row_number: usize,
    pub stable_id: String,
    pub action: P6XlsxRowAction,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct P6XlsxLanePreview {
    pub subject_area: P6XlsxSubjectArea,
    pub headers_valid: bool,
    pub missing_headers: Vec<String>,
    pub row_previews: Vec<P6XlsxRowPreview>,
}

/// Previews a P6-compatible XLSX subject-area import against `state`, validating required headers
/// and surfacing non-updateable fields and row-level adds/changes/deletes.
pub fn preview_p6_xlsx_lane(
    state: &AuthoringModelState,
    subject_area: P6XlsxSubjectArea,
    headers: &[String],
    rows: &[BTreeMap<String, String>],
) -> P6XlsxLanePreview {
    let required: &[&str] = match subject_area {
        P6XlsxSubjectArea::Task => &["task_code", "task_name", "status_code"],
        P6XlsxSubjectArea::TaskPred => &["task_id", "pred_task_id", "pred_type"],
        P6XlsxSubjectArea::TaskRsrc => &["task_id", "rsrc_id"],
        P6XlsxSubjectArea::Wbs => &["wbs_short_name", "wbs_name"],
    };
    let header_set: BTreeSet<&str> = headers.iter().map(String::as_str).collect();
    let missing_headers: Vec<String> = required
        .iter()
        .filter(|h| !header_set.contains(**h))
        .map(|s| (*s).to_string())
        .collect();
    let headers_valid = missing_headers.is_empty();

    let existing_codes: BTreeSet<&str> = state
        .activities
        .iter()
        .map(|a| a.activity_code.as_str())
        .collect();

    let mut row_previews = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let stable_id = row
            .get("task_code")
            .or_else(|| row.get("wbs_short_name"))
            .cloned()
            .unwrap_or_else(|| format!("ROW-{}", idx + 2));

        if row.contains_key("delete_record_flag")
            && row
                .get("delete_record_flag")
                .is_some_and(|v| v.eq_ignore_ascii_case("Y"))
        {
            row_previews.push(P6XlsxRowPreview {
                row_number: idx + 2,
                stable_id,
                action: P6XlsxRowAction::Delete,
                detail: "Explicit delete_record_flag=Y".to_string(),
            });
            continue;
        }
        if row.contains_key("create_date") {
            row_previews.push(P6XlsxRowPreview {
                row_number: idx + 2,
                stable_id,
                action: P6XlsxRowAction::RejectedNonUpdateable,
                detail: "Field `create_date` is non-updateable in P6 XLSX lane".to_string(),
            });
            continue;
        }
        let action = if existing_codes.contains(stable_id.as_str()) {
            P6XlsxRowAction::Change
        } else {
            P6XlsxRowAction::Add
        };
        row_previews.push(P6XlsxRowPreview {
            row_number: idx + 2,
            stable_id,
            action,
            detail: "Validated against P6 XLSX subject area".to_string(),
        });
    }

    P6XlsxLanePreview {
        subject_area,
        headers_valid,
        missing_headers,
        row_previews,
    }
}
