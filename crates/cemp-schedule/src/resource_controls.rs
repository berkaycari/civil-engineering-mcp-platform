//! P6-H10 Complete Resource Hierarchies, Roles, Effective-Dated Rate Bands,
//! Resource Curves, Usage/Overload Analysis, Repeatable Local Heuristic Leveling,
//! Activity Expenses & Manual Future Buckets.

use crate::activity::ActivityStatus;
use crate::cost::{CostAmount, CostError, CurrencyCode, ExactDecimal, Money, RoundingMode};
use crate::ids::{
    ActivityId, CalendarId, CostAccountId, ProjectId, ResourceAssignmentId, ResourceId,
};
use crate::resource::ResourceUnit;
use crate::time::CalendarDate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Canonical heuristic method label separating local resource leveling from live P6 host runs.
pub const LOCAL_LEVELING_METHOD_LABEL: &str = "cemp-heuristic-serial-priority.v1";

/// Classification of resource rate categories compatible with Primavera P6 `RSRCRATE`.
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
pub enum RateType {
    #[default]
    PricePerUnit,
    CostPerQty,
    RateType1,
    RateType2,
    RateType3,
    RateType4,
    RateType5,
    Overtime,
}

/// Origin of a evaluated cost or period spread line preventing double counting.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CostOrigin {
    CalculatedFromEffectiveRate,
    OverriddenAssignmentRate,
    ImportedPostedActual,
}

/// Spread line source attribution distinguishing curves, manual buckets, stored actuals, and expenses.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SpreadSourceOrigin {
    AssignmentCurve,
    ManualFutureBucket,
    ImportedStoredPeriodValue,
    ActivityExpense,
}

/// Primavera-compatible expense accrual timing rule.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExpenseAccrualRule {
    StartOfActivity,
    UniformOverActivity,
    EndOfActivity,
}

/// Node in a project/enterprise resource hierarchy tree with explicit capacity calendar binding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ResourceHierarchyNode {
    pub resource_id: ResourceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_resource_id: Option<ResourceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_id: Option<CalendarId>,
    pub max_units_per_hour: ExactDecimal,
}

/// Shared planning role assignable prior to or alongside specific named resources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RoleDefinition {
    pub role_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_resource_id: Option<ResourceId>,
    pub unit_of_measure: ResourceUnit,
}

/// Authorized substitution mapping allowing alternate role coverage with explicit scaling factor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RoleSubstitutionRule {
    pub from_role_id: String,
    pub to_role_id: String,
    pub equivalency_factor: ExactDecimal,
    pub priority_rank: u32,
}

/// Effective-dated price/availability band (`RSRCRATE` / rate schedule semantics).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ResourceRateBand {
    pub band_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_id: Option<ResourceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_id: Option<String>,
    pub rate_type: RateType,
    pub effective_from: CalendarDate,
    pub unit_rate: ExactDecimal,
    pub currency: CurrencyCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_units_per_period: Option<ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overtime_multiplier: Option<ExactDecimal>,
    pub rate_source: String,
}

/// Selects the active rate band for a `(resource_id / role_id, rate_type, as_of)` lookup
/// deterministically, independent of input slice ordering.
pub fn resolve_effective_rate_band(
    bands: &[ResourceRateBand],
    resource_id: Option<&ResourceId>,
    role_id: Option<&str>,
    rate_type: RateType,
    as_of: CalendarDate,
) -> Option<ResourceRateBand> {
    bands
        .iter()
        .filter(|b| {
            b.rate_type == rate_type
                && b.effective_from <= as_of
                && ((resource_id.is_some() && b.resource_id.as_ref() == resource_id)
                    || (role_id.is_some() && b.role_id.as_deref() == role_id))
        })
        .max_by(|a, b| {
            a.effective_from
                .cmp(&b.effective_from)
                .then_with(|| a.band_id.cmp(&b.band_id))
        })
        .cloned()
}

/// Normalized distribution curve specified in integer basis points (`sum == 10_000`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ResourceCurve {
    pub curve_id: String,
    pub name: String,
    pub interval_bps: Vec<u16>,
}

impl ResourceCurve {
    /// Validates non-empty basis-point weights summing exactly to `10_000` (`100.00%`).
    pub fn validate(&self) -> Result<(), ResourceControlsError> {
        if self.interval_bps.is_empty() {
            return Err(ResourceControlsError::InvalidCurve {
                curve_id: self.curve_id.clone(),
                reason: "interval_bps cannot be empty".to_string(),
            });
        }
        let sum: u32 = self.interval_bps.iter().map(|&v| u32::from(v)).sum();
        if sum != 10_000 {
            return Err(ResourceControlsError::InvalidCurve {
                curve_id: self.curve_id.clone(),
                reason: format!("interval_bps must sum to 10000 bps, found {sum}"),
            });
        }
        Ok(())
    }
}

/// Period demand window fed into effective-dated assignment costing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AssignmentPeriodWindow {
    pub period_id: String,
    pub effective_date: CalendarDate,
    pub planned_units: ExactDecimal,
    pub overtime_units: ExactDecimal,
}

/// Input specification for evaluating a rate-band and curve-aware resource assignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AssignmentSpreadEvaluationInput {
    pub assignment_id: ResourceAssignmentId,
    pub project_id: ProjectId,
    pub activity_id: ActivityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_id: Option<ResourceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_id: Option<String>,
    pub rate_type: RateType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_override: Option<ExactDecimal>,
    pub period_windows: Vec<AssignmentPeriodWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<ResourceCurve>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_posted_actual_cost: Option<Money>,
    pub costing_policy_note: String,
}

/// Evaluated period cost line carrying full rate-band, curve, and origin provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PeriodSpreadCostLine {
    pub period_id: String,
    pub effective_date: CalendarDate,
    pub rate_band_id: String,
    pub units: ExactDecimal,
    pub overtime_units: ExactDecimal,
    pub effective_rate: ExactDecimal,
    pub currency: CurrencyCode,
    pub calculated_cost: ExactDecimal,
    pub cost_origin: CostOrigin,
    pub rate_source: String,
}

/// Complete effective-dated assignment evaluation separating calculated vs posted actuals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EvaluatedRateBandAssignment {
    pub assignment_id: ResourceAssignmentId,
    pub currency: CurrencyCode,
    pub calculated_total_cost: ExactDecimal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_posted_actual_cost: Option<Money>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variance_calculated_minus_posted: Option<ExactDecimal>,
    pub lines: Vec<PeriodSpreadCostLine>,
    pub costing_policy_note: String,
}

/// Evaluates an assignment across effective-dated rate bands, optional rate overrides,
/// optional resource curves, and overtime multipliers without conflating posted actuals.
pub fn evaluate_effective_dated_assignment_cost(
    input: &AssignmentSpreadEvaluationInput,
    bands: &[ResourceRateBand],
) -> Result<EvaluatedRateBandAssignment, ResourceControlsError> {
    if let Some(ref curve) = input.curve {
        curve.validate()?;
        if curve.interval_bps.len() != input.period_windows.len() {
            return Err(ResourceControlsError::InvalidCurve {
                curve_id: curve.curve_id.clone(),
                reason: format!(
                    "curve interval count ({}) does not match period_windows count ({})",
                    curve.interval_bps.len(),
                    input.period_windows.len()
                ),
            });
        }
    }
    if input.period_windows.is_empty() {
        return Err(ResourceControlsError::MissingPeriodWindows(
            input.assignment_id.to_string(),
        ));
    }

    let ten_thousand = ExactDecimal::from_i64(10_000);
    let total_raw_units = input.period_windows.iter().try_fold(
        ExactDecimal::ZERO,
        |acc, w| -> Result<ExactDecimal, CostError> { acc.checked_add(w.planned_units) },
    )?;

    let mut lines = Vec::with_capacity(input.period_windows.len());
    let mut currency: Option<CurrencyCode> = None;
    let mut total_cost = ExactDecimal::ZERO;

    for (idx, w) in input.period_windows.iter().enumerate() {
        let band = resolve_effective_rate_band(
            bands,
            input.resource_id.as_ref(),
            input.role_id.as_deref(),
            input.rate_type,
            w.effective_date,
        )
        .ok_or_else(|| ResourceControlsError::MissingEffectiveRateBand {
            assignment_id: input.assignment_id.to_string(),
            effective_date: w.effective_date.to_string(),
        })?;

        if let Some(ref cur) = currency {
            if cur != &band.currency {
                return Err(ResourceControlsError::MixedCurrencyInAssignment {
                    assignment_id: input.assignment_id.to_string(),
                    expected: cur.to_string(),
                    actual: band.currency.to_string(),
                });
            }
        } else {
            currency = Some(band.currency.clone());
        }

        let eff_units = if let Some(ref curve) = input.curve {
            let weight = ExactDecimal::from_i64(i64::from(curve.interval_bps[idx]));
            let numerator = total_raw_units.checked_mul(weight)?;
            numerator.checked_div_rounded(ten_thousand, 6, RoundingMode::HalfUp)?
        } else {
            w.planned_units
        };

        let (eff_rate, cost_origin) = match input.rate_override {
            Some(ovr) => (ovr, CostOrigin::OverriddenAssignmentRate),
            None => (band.unit_rate, CostOrigin::CalculatedFromEffectiveRate),
        };

        let regular_cost = eff_units.checked_mul(eff_rate)?;
        let ot_cost = if w.overtime_units.is_positive() {
            let mult = band.overtime_multiplier.unwrap_or(ExactDecimal::ONE);
            w.overtime_units.checked_mul(eff_rate)?.checked_mul(mult)?
        } else {
            ExactDecimal::ZERO
        };

        let line_cost = regular_cost
            .checked_add(ot_cost)?
            .round_to_scale(2, RoundingMode::HalfUp)?;
        total_cost = total_cost.checked_add(line_cost)?;

        lines.push(PeriodSpreadCostLine {
            period_id: w.period_id.clone(),
            effective_date: w.effective_date,
            rate_band_id: band.band_id,
            units: eff_units,
            overtime_units: w.overtime_units,
            effective_rate: eff_rate,
            currency: band.currency,
            calculated_cost: line_cost,
            cost_origin,
            rate_source: band.rate_source,
        });
    }

    let resolved_currency = currency.expect("period_windows verified non-empty");
    let variance = if let Some(ref posted) = input.imported_posted_actual_cost {
        if posted.currency != resolved_currency {
            return Err(ResourceControlsError::MixedCurrencyInAssignment {
                assignment_id: input.assignment_id.to_string(),
                expected: resolved_currency.to_string(),
                actual: posted.currency.to_string(),
            });
        }
        Some(total_cost.checked_sub(posted.amount)?)
    } else {
        None
    };

    Ok(EvaluatedRateBandAssignment {
        assignment_id: input.assignment_id.clone(),
        currency: resolved_currency,
        calculated_total_cost: total_cost,
        imported_posted_actual_cost: input.imported_posted_actual_cost.clone(),
        variance_calculated_minus_posted: variance,
        lines,
        costing_policy_note: input.costing_policy_note.clone(),
    })
}

/// Demand contribution from one project/activity toward a resource period.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PeriodUsageDemandEntry {
    pub project_id: ProjectId,
    pub activity_id: ActivityId,
    pub resource_id: ResourceId,
    pub period_id: String,
    pub demanded_units: ExactDecimal,
}

/// Eligible calendar capacity for one resource in one period.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PeriodCapacitySlot {
    pub resource_id: ResourceId,
    pub period_id: String,
    pub calendar_id: CalendarId,
    pub eligible_capacity_units: ExactDecimal,
}

/// Cross-project resource usage and overload summary per `(resource_id, period_id)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ResourceUsagePeriodReport {
    pub resource_id: ResourceId,
    pub period_id: String,
    pub project_demands: BTreeMap<String, ExactDecimal>,
    pub total_demand: ExactDecimal,
    pub eligible_capacity: ExactDecimal,
    pub overload_units: ExactDecimal,
    pub is_overloaded: bool,
}

/// Computes single- or cross-project resource usage and overloads against eligible capacity calendars.
pub fn compute_resource_usage_by_period(
    demands: &[PeriodUsageDemandEntry],
    capacities: &[PeriodCapacitySlot],
) -> Result<Vec<ResourceUsagePeriodReport>, ResourceControlsError> {
    let mut cap_map: BTreeMap<(&ResourceId, &str), ExactDecimal> = BTreeMap::new();
    for c in capacities {
        cap_map.insert(
            (&c.resource_id, c.period_id.as_str()),
            c.eligible_capacity_units,
        );
    }

    let mut grouped: BTreeMap<(ResourceId, String), BTreeMap<String, ExactDecimal>> =
        BTreeMap::new();
    for d in demands {
        let proj_map = grouped
            .entry((d.resource_id.clone(), d.period_id.clone()))
            .or_default();
        let cur = proj_map
            .entry(d.project_id.to_string())
            .or_insert(ExactDecimal::ZERO);
        *cur = cur.checked_add(d.demanded_units)?;
    }

    let mut out = Vec::with_capacity(grouped.len());
    for ((res_id, period_id), project_demands) in grouped {
        let mut total_demand = ExactDecimal::ZERO;
        for amt in project_demands.values() {
            total_demand = total_demand.checked_add(*amt)?;
        }
        let eligible_capacity = cap_map
            .get(&(&res_id, period_id.as_str()))
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let diff = total_demand.checked_sub(eligible_capacity)?;
        let overload_units = if diff.is_positive() {
            diff
        } else {
            ExactDecimal::ZERO
        };
        let is_overloaded = overload_units.is_positive();

        out.push(ResourceUsagePeriodReport {
            resource_id: res_id,
            period_id,
            project_demands,
            total_demand,
            eligible_capacity,
            overload_units,
            is_overloaded,
        });
    }
    Ok(out)
}

/// Input activity node for repeatable heuristic local resource leveling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LevelingActivityInput {
    pub activity_id: ActivityId,
    pub status: ActivityStatus,
    pub is_milestone: bool,
    pub early_start_day: i64,
    pub duration_days: i64,
    pub priority: u32,
    pub predecessors: Vec<ActivityId>,
    pub resource_demands: BTreeMap<ResourceId, ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_permitted_delay_days: Option<i64>,
}

/// Daily capacity limit for one resource during local leveling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LevelingResourceCapacity {
    pub resource_id: ResourceId,
    pub daily_capacity: ExactDecimal,
}

/// Per-activity result from local heuristic leveling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocalLeveledActivityOutcome {
    pub activity_id: ActivityId,
    pub original_start_day: i64,
    pub leveled_start_day: i64,
    pub leveled_finish_day: i64,
    pub delay_days: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unchanged_reason: Option<String>,
}

/// Complete repeatable local resource leveling result explicitly labeled with method provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocalLevelingResult {
    pub method_label: String,
    pub outcomes: BTreeMap<ActivityId, LocalLeveledActivityOutcome>,
    pub impacted_milestone_ids: Vec<ActivityId>,
    pub exceeded_permitted_delay_ids: Vec<ActivityId>,
    pub repeatability_sha256: String,
}

/// Readback snapshot captured from a host Primavera P6 resource leveling run for separate comparison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HostLeveledReadbackSnapshot {
    pub host_build: String,
    pub settings_summary: String,
    pub priorities_summary: String,
    pub host_log_lines: Vec<String>,
}

/// Deterministic serial priority-based local resource leveling (`cemp-heuristic-serial-priority.v1`).
/// Preserves completed activities unchanged, keeps in-progress actual starts, and respects predecessors.
pub fn level_resources_local(
    activities: &[LevelingActivityInput],
    capacities: &[LevelingResourceCapacity],
) -> Result<LocalLevelingResult, ResourceControlsError> {
    let cap_map: BTreeMap<&ResourceId, ExactDecimal> = capacities
        .iter()
        .map(|c| (&c.resource_id, c.daily_capacity))
        .collect();

    // Canonical priority order independent of input slice ordering
    let mut ordered: Vec<&LevelingActivityInput> = activities.iter().collect();
    ordered.sort_by(|a, b| {
        let completed_rank = |st: ActivityStatus| match st {
            ActivityStatus::Completed => 0u8,
            ActivityStatus::InProgress => 1u8,
            _ => 2u8,
        };
        completed_rank(a.status)
            .cmp(&completed_rank(b.status))
            .then_with(|| a.early_start_day.cmp(&b.early_start_day))
            .then_with(|| a.priority.cmp(&b.priority))
            .then_with(|| a.activity_id.cmp(&b.activity_id))
    });

    let mut usage_grid: BTreeMap<(ResourceId, i64), ExactDecimal> = BTreeMap::new();
    let mut outcomes: BTreeMap<ActivityId, LocalLeveledActivityOutcome> = BTreeMap::new();
    let mut impacted_milestone_ids = Vec::new();
    let mut exceeded_permitted_delay_ids = Vec::new();

    // First reserve completed & in-progress work so competing unstarted work sees real remaining room
    // and ensure multiple passes if predecessors appear later in sort order.
    let mut remaining_queue = ordered;
    let mut stalled_guard = 0usize;
    while !remaining_queue.is_empty() {
        let prev_len = remaining_queue.len();
        let mut next_queue = Vec::new();
        for act in remaining_queue {
            if !act.predecessors.iter().all(|p| outcomes.contains_key(p)) {
                next_queue.push(act);
                continue;
            }
            let pred_finish = act
                .predecessors
                .iter()
                .map(|p| outcomes[p].leveled_finish_day)
                .max()
                .unwrap_or(act.early_start_day);

            let (leveled_start, leveled_finish, unchanged_reason) = match act.status {
                ActivityStatus::Completed => (
                    act.early_start_day,
                    act.early_start_day + act.duration_days,
                    Some("Completed activity preserved immutable".to_string()),
                ),
                ActivityStatus::InProgress => {
                    let s = act.early_start_day;
                    let f = s + act.duration_days;
                    for d in s..f {
                        for (res_id, req) in &act.resource_demands {
                            let entry = usage_grid
                                .entry((res_id.clone(), d))
                                .or_insert(ExactDecimal::ZERO);
                            *entry = entry.checked_add(*req)?;
                        }
                    }
                    (
                        s,
                        f,
                        Some("In-progress actual start preserved during leveling".to_string()),
                    )
                }
                _ => {
                    let earliest_start = act.early_start_day.max(pred_finish);
                    if act.duration_days == 0 || act.resource_demands.is_empty() {
                        (earliest_start, earliest_start + act.duration_days, None)
                    } else {
                        let mut cand_start = earliest_start;
                        loop {
                            let fits = (cand_start..cand_start + act.duration_days).all(|day| {
                                act.resource_demands.iter().all(|(res_id, req)| {
                                    let cap =
                                        cap_map.get(res_id).copied().unwrap_or(ExactDecimal::ZERO);
                                    let used = usage_grid
                                        .get(&(res_id.clone(), day))
                                        .copied()
                                        .unwrap_or(ExactDecimal::ZERO);
                                    used.checked_add(*req).is_ok_and(|sum| sum <= cap)
                                })
                            });
                            if fits || cand_start - earliest_start > 10_000 {
                                break;
                            }
                            cand_start += 1;
                        }
                        for day in cand_start..cand_start + act.duration_days {
                            for (res_id, req) in &act.resource_demands {
                                let entry = usage_grid
                                    .entry((res_id.clone(), day))
                                    .or_insert(ExactDecimal::ZERO);
                                *entry = entry.checked_add(*req)?;
                            }
                        }
                        (cand_start, cand_start + act.duration_days, None)
                    }
                }
            };

            let delay_days = leveled_start - act.early_start_day;
            if act.is_milestone && delay_days > 0 {
                impacted_milestone_ids.push(act.activity_id.clone());
            }
            if let Some(max_d) = act.max_permitted_delay_days {
                if delay_days > max_d {
                    exceeded_permitted_delay_ids.push(act.activity_id.clone());
                }
            }

            outcomes.insert(
                act.activity_id.clone(),
                LocalLeveledActivityOutcome {
                    activity_id: act.activity_id.clone(),
                    original_start_day: act.early_start_day,
                    leveled_start_day: leveled_start,
                    leveled_finish_day: leveled_finish,
                    delay_days,
                    unchanged_reason,
                },
            );
        }
        if next_queue.len() == prev_len {
            stalled_guard += 1;
            if stalled_guard > 1 {
                return Err(ResourceControlsError::MissingOrCyclicLevelingPredecessor);
            }
        } else {
            stalled_guard = 0;
        }
        remaining_queue = next_queue;
    }

    impacted_milestone_ids.sort();
    exceeded_permitted_delay_ids.sort();

    let canonical_bytes = serde_json::to_vec(&(
        LOCAL_LEVELING_METHOD_LABEL,
        &outcomes,
        &impacted_milestone_ids,
        &exceeded_permitted_delay_ids,
    ))
    .map_err(|e| ResourceControlsError::Serialization(e.to_string()))?;
    let repeatability_sha256 = hex::encode(Sha256::digest(&canonical_bytes));

    Ok(LocalLevelingResult {
        method_label: LOCAL_LEVELING_METHOD_LABEL.to_string(),
        outcomes,
        impacted_milestone_ids,
        exceeded_permitted_delay_ids,
        repeatability_sha256,
    })
}

/// Activity expense definition with accrual rule (`TASKCOST` semantics).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityExpense {
    pub expense_id: String,
    pub activity_id: ActivityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account_id: Option<CostAccountId>,
    pub description: String,
    pub accrual_rule: ExpenseAccrualRule,
    pub planned_amount: CostAmount,
    pub actual_amount: CostAmount,
    pub remaining_amount: CostAmount,
}

/// Explicit period-level manual future bucket override for a resource assignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ManualFutureBucket {
    pub bucket_id: String,
    pub assignment_id: ResourceAssignmentId,
    pub period_id: String,
    pub amount: ExactDecimal,
    pub currency: CurrencyCode,
    pub origin: SpreadSourceOrigin,
}

/// Spread period line emitted by [`spread_activity_expense`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityExpenseSpreadLine {
    pub period_id: String,
    pub expense_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account_id: Option<CostAccountId>,
    pub accrual_rule: ExpenseAccrualRule,
    pub origin: SpreadSourceOrigin,
    pub currency: CurrencyCode,
    pub planned: ExactDecimal,
    pub actual: ExactDecimal,
    pub remaining: ExactDecimal,
}

/// Spreads an [`ActivityExpense`] cleanly over `period_ids` according to its [`ExpenseAccrualRule`],
/// allocating exact-decimal rounding residuals deterministically to avoid penny drift.
pub fn spread_activity_expense(
    expense: &ActivityExpense,
    period_ids: &[String],
) -> Result<Vec<ActivityExpenseSpreadLine>, ResourceControlsError> {
    if period_ids.is_empty() {
        return Err(ResourceControlsError::MissingPeriodWindows(
            expense.expense_id.clone(),
        ));
    }
    let currency = match (
        &expense.planned_amount,
        &expense.actual_amount,
        &expense.remaining_amount,
    ) {
        (CostAmount::Known(m), _, _)
        | (_, CostAmount::Known(m), _)
        | (_, _, CostAmount::Known(m)) => m.currency.clone(),
        _ => return Ok(Vec::new()),
    };

    let known_or_zero = |ca: &CostAmount| -> Result<ExactDecimal, ResourceControlsError> {
        match ca {
            CostAmount::Known(m) => {
                if m.currency != currency {
                    return Err(ResourceControlsError::MixedCurrencyInAssignment {
                        assignment_id: expense.expense_id.clone(),
                        expected: currency.to_string(),
                        actual: m.currency.to_string(),
                    });
                }
                Ok(m.amount)
            }
            CostAmount::Unknown { .. } => Ok(ExactDecimal::ZERO),
        }
    };

    let total_p = known_or_zero(&expense.planned_amount)?;
    let total_a = known_or_zero(&expense.actual_amount)?;
    let total_r = known_or_zero(&expense.remaining_amount)?;

    let p_alloc = allocate_exact_across_periods(total_p, period_ids.len(), expense.accrual_rule)?;
    let a_alloc = allocate_exact_across_periods(total_a, period_ids.len(), expense.accrual_rule)?;
    let r_alloc = allocate_exact_across_periods(total_r, period_ids.len(), expense.accrual_rule)?;

    Ok(period_ids
        .iter()
        .enumerate()
        .map(|(i, pid)| ActivityExpenseSpreadLine {
            period_id: pid.clone(),
            expense_id: expense.expense_id.clone(),
            cost_account_id: expense.cost_account_id.clone(),
            accrual_rule: expense.accrual_rule,
            origin: SpreadSourceOrigin::ActivityExpense,
            currency: currency.clone(),
            planned: p_alloc[i],
            actual: a_alloc[i],
            remaining: r_alloc[i],
        })
        .collect())
}

fn allocate_exact_across_periods(
    total: ExactDecimal,
    count: usize,
    rule: ExpenseAccrualRule,
) -> Result<Vec<ExactDecimal>, CostError> {
    let mut out = vec![ExactDecimal::ZERO; count];
    match rule {
        ExpenseAccrualRule::StartOfActivity => out[0] = total,
        ExpenseAccrualRule::EndOfActivity => out[count - 1] = total,
        ExpenseAccrualRule::UniformOverActivity => {
            let n = ExactDecimal::from_i64(count as i64);
            let each = total.checked_div_rounded(n, 2, RoundingMode::TruncateTowardZero)?;
            let mut sum = ExactDecimal::ZERO;
            for item in out.iter_mut() {
                *item = each;
                sum = sum.checked_add(each)?;
            }
            let residual = total.checked_sub(sum)?;
            out[count - 1] = out[count - 1].checked_add(residual)?;
        }
    }
    Ok(out)
}

/// Source-attributed spread totals reconciling curves, manual buckets, stored actuals, and expenses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SpreadSourceReconciliation {
    pub totals_by_origin_and_currency: BTreeMap<(String, String), ExactDecimal>,
    pub grand_totals_by_currency: BTreeMap<String, ExactDecimal>,
}

/// Reconciles spread sources across assignment curve lines, manual future buckets, and expenses,
/// failing closed on double allocation if both a curve line and manual bucket occupy the same slot.
pub fn reconcile_spread_sources(
    assignment_evaluations: &[EvaluatedRateBandAssignment],
    manual_buckets: &[ManualFutureBucket],
    expense_lines: &[ActivityExpenseSpreadLine],
) -> Result<SpreadSourceReconciliation, ResourceControlsError> {
    let mut totals_by_origin_and_currency: BTreeMap<(String, String), ExactDecimal> =
        BTreeMap::new();
    let mut grand_totals_by_currency: BTreeMap<String, ExactDecimal> = BTreeMap::new();
    let mut occupied_curve_slots: BTreeSet<(ResourceAssignmentId, String)> = BTreeSet::new();

    for eval in assignment_evaluations {
        for line in &eval.lines {
            occupied_curve_slots.insert((eval.assignment_id.clone(), line.period_id.clone()));
            let origin_key = match line.cost_origin {
                CostOrigin::ImportedPostedActual => {
                    format!("{:?}", SpreadSourceOrigin::ImportedStoredPeriodValue)
                }
                _ => format!("{:?}", SpreadSourceOrigin::AssignmentCurve),
            };
            add_origin_amt(
                &mut totals_by_origin_and_currency,
                &mut grand_totals_by_currency,
                origin_key,
                line.currency.to_string(),
                line.calculated_cost,
            )?;
        }
    }

    for mb in manual_buckets {
        if occupied_curve_slots.contains(&(mb.assignment_id.clone(), mb.period_id.clone())) {
            return Err(ResourceControlsError::DuplicateSpreadAllocation {
                assignment_id: mb.assignment_id.to_string(),
                period_id: mb.period_id.clone(),
            });
        }
        add_origin_amt(
            &mut totals_by_origin_and_currency,
            &mut grand_totals_by_currency,
            format!("{:?}", mb.origin),
            mb.currency.to_string(),
            mb.amount,
        )?;
    }

    for exp in expense_lines {
        add_origin_amt(
            &mut totals_by_origin_and_currency,
            &mut grand_totals_by_currency,
            format!("{:?}", exp.origin),
            exp.currency.to_string(),
            exp.planned,
        )?;
    }

    Ok(SpreadSourceReconciliation {
        totals_by_origin_and_currency,
        grand_totals_by_currency,
    })
}

fn add_origin_amt(
    origin_map: &mut BTreeMap<(String, String), ExactDecimal>,
    grand_map: &mut BTreeMap<String, ExactDecimal>,
    origin: String,
    currency: String,
    amount: ExactDecimal,
) -> Result<(), CostError> {
    let e1 = origin_map
        .entry((origin, currency.clone()))
        .or_insert(ExactDecimal::ZERO);
    *e1 = e1.checked_add(amount)?;
    let e2 = grand_map.entry(currency).or_insert(ExactDecimal::ZERO);
    *e2 = e2.checked_add(amount)?;
    Ok(())
}

/// Errors emitted by P6-H10 resource controls, leveling, and expense modules.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ResourceControlsError {
    #[error(transparent)]
    Cost(#[from] CostError),
    #[error("Invalid resource curve '{curve_id}': {reason}")]
    InvalidCurve { curve_id: String, reason: String },
    #[error("No effective rate band found for assignment '{assignment_id}' on {effective_date}")]
    MissingEffectiveRateBand {
        assignment_id: String,
        effective_date: String,
    },
    #[error(
        "Mixed currency inside assignment '{assignment_id}': expected {expected}, found {actual}"
    )]
    MixedCurrencyInAssignment {
        assignment_id: String,
        expected: String,
        actual: String,
    },
    #[error("Assignment/expense '{0}' requires at least one period window")]
    MissingPeriodWindows(String),
    #[error("Local leveling network contains a missing or cyclic predecessor")]
    MissingOrCyclicLevelingPredecessor,
    #[error("Duplicate spread allocation for assignment '{assignment_id}' period '{period_id}'")]
    DuplicateSpreadAllocation {
        assignment_id: String,
        period_id: String,
    },
    #[error("Serialization error: {0}")]
    Serialization(String),
}
