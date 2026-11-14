//! Activity cost composition, double-counting prevention, and unknown-cost tracking.
//!
//! Resolves effective planned, actual, and remaining costs for every [`Activity`]
//! from activity-level control budgets and evaluated [`EvaluatedAssignmentCost`]s
//! while guaranteeing that no underlying cost is ever counted twice.

use crate::activity::Activity;
use crate::cost::{CostAmount, CostError, CurrencyCode, ExactDecimal, Money};
use crate::fx::{FxConversionRecord, FxConverter, FxError};
use crate::ids::{ActivityId, CostAccountId, ResourceAssignmentId, WbsId};
use crate::resource_cost::EvaluatedAssignmentCost;
use crate::schema::ScheduleModel;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Policy governing cost precedence when both activity control budgets and
/// detailed resource assignments are present.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CostCompositionPolicy {
    /// Detailed resource assignment totals govern effective activity cost; activity
    /// budget serves as a non-additive control total, emitting reconciliation
    /// variances if they differ (default).
    #[default]
    ResourceDetailTakesPrecedence,
    /// Explicit activity control budget governs effective activity cost when present,
    /// cross-checked against resource assignment sums without double counting.
    ActivityControlTakesPrecedence,
    /// Fails closed if both known activity control budget and complete resource
    /// assignment detail exist and disagree.
    StrictReconciliation,
}

/// Errors raised by budget composition and reconciliation.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum BudgetError {
    #[error(transparent)]
    Cost(#[from] CostError),
    #[error(transparent)]
    Fx(#[from] FxError),
    #[error("Duplicate activity_id '{activity_id}'")]
    DuplicateActivity { activity_id: ActivityId },
    #[error("Resource assignment '{assignment_id}' references unknown activity '{activity_id}'")]
    UnknownActivityReference {
        assignment_id: ResourceAssignmentId,
        activity_id: ActivityId,
    },
    #[error(
        "Strict reconciliation failure on activity '{activity_id}' ({phase}): control budget disagrees with resource detail: {reason}"
    )]
    ControlDetailMismatch {
        activity_id: ActivityId,
        phase: String,
        reason: String,
    },
}

/// Provenance tag identifying the cost basis chosen for an activity phase.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ActivityCostBasis {
    ActivityControlBudget,
    ResourceAssignmentSum,
    AgreedBudgetAndResources,
    ResourceDetailWithControlVariance,
    ActivityControlWithResourceVariance,
    AmbiguousPartialResourcesVsControl,
    Unknown,
}

/// Explicit reference to an unknown/missing cost item preventing full completeness.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnknownCostRef {
    pub entity_kind: String,
    pub entity_id: String,
    pub phase: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Deterministic multi-currency cost accumulator explicitly tracking completeness.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostBucketSummary {
    /// Known subtotals grouped strictly by currency code (no silent cross-currency addition).
    pub known_totals_by_currency: BTreeMap<CurrencyCode, ExactDecimal>,
    /// Number of constituent unknown cost items encountered.
    pub unknown_item_count: usize,
    /// `true` iff `unknown_item_count == 0`.
    pub is_complete: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unknown_references: Vec<UnknownCostRef>,
}

impl CostBucketSummary {
    /// Creates an empty complete bucket.
    pub fn empty_complete() -> Self {
        Self {
            known_totals_by_currency: BTreeMap::new(),
            unknown_item_count: 0,
            is_complete: true,
            unknown_references: Vec::new(),
        }
    }

    /// Adds a known monetary amount in its explicit currency.
    pub fn add_known_money(&mut self, money: &Money) -> Result<(), CostError> {
        let entry = self
            .known_totals_by_currency
            .entry(money.currency.clone())
            .or_insert(ExactDecimal::ZERO);
        *entry = entry.checked_add(money.amount)?;
        Ok(())
    }

    /// Records an unknown cost reference and marks this summary incomplete.
    pub fn record_unknown(&mut self, reference: UnknownCostRef) {
        self.unknown_item_count += 1;
        self.is_complete = false;
        self.unknown_references.push(reference);
    }

    /// Merges another [`CostBucketSummary`] into `self` deterministically by currency.
    pub fn merge_from(&mut self, other: &Self) -> Result<(), CostError> {
        for (curr, amt) in &other.known_totals_by_currency {
            let entry = self
                .known_totals_by_currency
                .entry(curr.clone())
                .or_insert(ExactDecimal::ZERO);
            *entry = entry.checked_add(*amt)?;
        }
        self.unknown_item_count += other.unknown_item_count;
        self.is_complete = self.unknown_item_count == 0;
        self.unknown_references
            .extend(other.unknown_references.iter().cloned());
        Ok(())
    }

    /// Returns a consolidated total in `target_currency` using `fx`, preserving completeness.
    pub fn convert_to_currency(
        &self,
        fx: &FxConverter,
        target_currency: &CurrencyCode,
    ) -> Result<ConvertedBucketTotal, FxError> {
        let mut total = ExactDecimal::ZERO;
        let mut conversions = Vec::new();
        for (curr, &amount) in &self.known_totals_by_currency {
            let money = Money::new(amount, curr.clone());
            let conv = fx.convert(&money, target_currency)?;
            total = total.checked_add(conv.target_money.amount)?;
            conversions.push(conv);
        }
        Ok(ConvertedBucketTotal {
            currency: target_currency.clone(),
            known_subtotal: total,
            unknown_item_count: self.unknown_item_count,
            is_complete: self.is_complete,
            fx_conversions: conversions,
        })
    }
}

/// Consolidated cost bucket total in a target currency with explicit FX provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConvertedBucketTotal {
    pub currency: CurrencyCode,
    pub known_subtotal: ExactDecimal,
    pub unknown_item_count: usize,
    pub is_complete: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fx_conversions: Vec<FxConversionRecord>,
}

/// Variance between activity control budget and aggregated resource detail (`control - detail`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ControlVsResourceVariance {
    pub activity_id: ActivityId,
    pub phase: String,
    pub currency: CurrencyCode,
    pub control_amount: ExactDecimal,
    pub resource_detail_amount: ExactDecimal,
    /// Signed difference: `control_amount - resource_detail_amount`.
    pub variance: ExactDecimal,
}

/// Structured observation emitted during activity cost composition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BudgetDiagnostic {
    pub code: String,
    pub activity_id: ActivityId,
    pub phase: String,
    pub message: String,
}

/// Complete non-double-counted cost profile for one [`Activity`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivityCostComposition {
    pub activity_id: ActivityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_id: Option<WbsId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account_id: Option<CostAccountId>,
    pub has_resource_assignments: bool,
    pub resource_assignment_ids: Vec<ResourceAssignmentId>,
    pub planned: CostBucketSummary,
    pub planned_basis: ActivityCostBasis,
    pub actual: CostBucketSummary,
    pub actual_basis: ActivityCostBasis,
    pub remaining: CostBucketSummary,
    pub remaining_basis: ActivityCostBasis,
    /// Recorded activity control budgets preserved separately for reconciliation reporting.
    pub control_budget: CostAmount,
    pub control_actual: CostAmount,
    pub control_remaining: CostAmount,
    /// Non-double-counted resource detail totals preserved separately for reconciliation reporting.
    pub resource_planned_detail: CostBucketSummary,
    pub resource_actual_detail: CostBucketSummary,
    pub resource_remaining_detail: CostBucketSummary,
}

/// Complete composed cost output across all activities in a [`ScheduleModel`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposedProjectCosts {
    pub activities: BTreeMap<ActivityId, ActivityCostComposition>,
    pub variances: Vec<ControlVsResourceVariance>,
    pub diagnostics: Vec<BudgetDiagnostic>,
}

/// Composes activity effective costs from activity control fields and evaluated
/// resource assignments without double counting.
pub fn compose_activity_costs(
    model: &ScheduleModel,
    evaluated_assignments: &[EvaluatedAssignmentCost],
    policy: CostCompositionPolicy,
    fx: Option<&FxConverter>,
) -> Result<ComposedProjectCosts, BudgetError> {
    let mut act_map: BTreeMap<ActivityId, &Activity> = BTreeMap::new();
    for act in &model.activities {
        if act_map.insert(act.activity_id.clone(), act).is_some() {
            return Err(BudgetError::DuplicateActivity {
                activity_id: act.activity_id.clone(),
            });
        }
    }

    let mut by_activity: BTreeMap<ActivityId, Vec<&EvaluatedAssignmentCost>> = BTreeMap::new();
    for eval in evaluated_assignments {
        if !act_map.contains_key(&eval.activity_id) {
            return Err(BudgetError::UnknownActivityReference {
                assignment_id: eval.resource_assignment_id.clone(),
                activity_id: eval.activity_id.clone(),
            });
        }
        by_activity
            .entry(eval.activity_id.clone())
            .or_default()
            .push(eval);
    }

    let mut result_activities = BTreeMap::new();
    let mut variances = Vec::new();
    let mut diagnostics = Vec::new();

    for (act_id, act) in act_map {
        let assigns = by_activity.get(&act_id).map(Vec::as_slice).unwrap_or(&[]);
        let has_assignments = !assigns.is_empty();
        let assignment_ids: Vec<ResourceAssignmentId> = assigns
            .iter()
            .map(|a| a.resource_assignment_id.clone())
            .collect();

        let (res_planned, res_actual, res_remaining) = aggregate_assignment_slices(assigns)?;

        let (planned, planned_basis) = resolve_phase_cost(
            &act_id,
            "planned",
            &act.budgeted_cost,
            &res_planned,
            has_assignments,
            policy,
            fx,
            &mut variances,
            &mut diagnostics,
        )?;
        let (actual, actual_basis) = resolve_phase_cost(
            &act_id,
            "actual",
            &act.actual_cost,
            &res_actual,
            has_assignments,
            policy,
            fx,
            &mut variances,
            &mut diagnostics,
        )?;
        let (remaining, remaining_basis) = resolve_phase_cost(
            &act_id,
            "remaining",
            &act.remaining_cost,
            &res_remaining,
            has_assignments,
            policy,
            fx,
            &mut variances,
            &mut diagnostics,
        )?;

        result_activities.insert(
            act_id.clone(),
            ActivityCostComposition {
                activity_id: act_id,
                wbs_id: act.wbs_id.clone(),
                cost_account_id: act.cost_account_id.clone(),
                has_resource_assignments: has_assignments,
                resource_assignment_ids: assignment_ids,
                planned,
                planned_basis,
                actual,
                actual_basis,
                remaining,
                remaining_basis,
                control_budget: act.budgeted_cost.clone(),
                control_actual: act.actual_cost.clone(),
                control_remaining: act.remaining_cost.clone(),
                resource_planned_detail: res_planned,
                resource_actual_detail: res_actual,
                resource_remaining_detail: res_remaining,
            },
        );
    }

    Ok(ComposedProjectCosts {
        activities: result_activities,
        variances,
        diagnostics,
    })
}

fn aggregate_assignment_slices(
    assigns: &[&EvaluatedAssignmentCost],
) -> Result<(CostBucketSummary, CostBucketSummary, CostBucketSummary), CostError> {
    let mut planned = CostBucketSummary::empty_complete();
    let mut actual = CostBucketSummary::empty_complete();
    let mut remaining = CostBucketSummary::empty_complete();

    for a in assigns {
        accumulate_cost_amount(
            &mut planned,
            &a.planned,
            "resource_assignment",
            a.resource_assignment_id.as_str(),
            "planned",
        )?;
        accumulate_cost_amount(
            &mut actual,
            &a.actual,
            "resource_assignment",
            a.resource_assignment_id.as_str(),
            "actual",
        )?;
        accumulate_cost_amount(
            &mut remaining,
            &a.remaining,
            "resource_assignment",
            a.resource_assignment_id.as_str(),
            "remaining",
        )?;
    }

    Ok((planned, actual, remaining))
}

fn accumulate_cost_amount(
    bucket: &mut CostBucketSummary,
    cost: &CostAmount,
    kind: &str,
    id: &str,
    phase: &str,
) -> Result<(), CostError> {
    match cost {
        CostAmount::Known(m) => bucket.add_known_money(m),
        CostAmount::Unknown { reason } => {
            bucket.record_unknown(UnknownCostRef {
                entity_kind: kind.to_string(),
                entity_id: id.to_string(),
                phase: phase.to_string(),
                reason: reason.clone(),
            });
            Ok(())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_phase_cost(
    act_id: &ActivityId,
    phase: &str,
    control: &CostAmount,
    res_detail: &CostBucketSummary,
    has_assignments: bool,
    policy: CostCompositionPolicy,
    fx: Option<&FxConverter>,
    variances: &mut Vec<ControlVsResourceVariance>,
    diagnostics: &mut Vec<BudgetDiagnostic>,
) -> Result<(CostBucketSummary, ActivityCostBasis), BudgetError> {
    if !has_assignments {
        let mut bucket = CostBucketSummary::empty_complete();
        accumulate_cost_amount(&mut bucket, control, "activity", act_id.as_str(), phase)?;
        let basis = if bucket.is_complete {
            ActivityCostBasis::ActivityControlBudget
        } else {
            diagnostics.push(BudgetDiagnostic {
                code: format!("UNKNOWN_ACTIVITY_{}", phase.to_ascii_uppercase()),
                activity_id: act_id.clone(),
                phase: phase.to_string(),
                message: format!("Activity '{act_id}' has unknown {phase} cost"),
            });
            ActivityCostBasis::Unknown
        };
        return Ok((bucket, basis));
    }

    // Activity has detailed resource assignments -> never sum control + detail.
    match control {
        CostAmount::Unknown { .. } => {
            let basis = if res_detail.is_complete {
                ActivityCostBasis::ResourceAssignmentSum
            } else {
                diagnostics.push(BudgetDiagnostic {
                    code: "INCOMPLETE_RESOURCE_COST_DETAIL".to_string(),
                    activity_id: act_id.clone(),
                    phase: phase.to_string(),
                    message: format!(
                        "Activity '{act_id}' {phase} resource detail has {} unknown item(s)",
                        res_detail.unknown_item_count
                    ),
                });
                ActivityCostBasis::ResourceAssignmentSum
            };
            Ok((res_detail.clone(), basis))
        }
        CostAmount::Known(ctrl_money) => {
            if !res_detail.is_complete {
                diagnostics.push(BudgetDiagnostic {
                    code: "AMBIGUOUS_COST_COMPOSITION".to_string(),
                    activity_id: act_id.clone(),
                    phase: phase.to_string(),
                    message: format!(
                        "Activity '{act_id}' ({phase}) has both a known control budget ({} {}) and incomplete resource assignments ({} unknown); retaining incomplete resource summary to avoid fabricating missing detail or double counting",
                        ctrl_money.amount, ctrl_money.currency, res_detail.unknown_item_count
                    ),
                });
                return Ok((
                    res_detail.clone(),
                    ActivityCostBasis::AmbiguousPartialResourcesVsControl,
                ));
            }

            // Compare control budget against resource assignment detail in matching currency.
            let comparable_detail = compare_control_vs_detail(ctrl_money, res_detail, fx)?;
            match comparable_detail {
                Some(detail_in_ctrl_curr) if detail_in_ctrl_curr == ctrl_money.amount => Ok((
                    res_detail.clone(),
                    ActivityCostBasis::AgreedBudgetAndResources,
                )),
                Some(detail_in_ctrl_curr) => {
                    let variance = ctrl_money.amount.checked_sub(detail_in_ctrl_curr)?;
                    variances.push(ControlVsResourceVariance {
                        activity_id: act_id.clone(),
                        phase: phase.to_string(),
                        currency: ctrl_money.currency.clone(),
                        control_amount: ctrl_money.amount,
                        resource_detail_amount: detail_in_ctrl_curr,
                        variance,
                    });
                    diagnostics.push(BudgetDiagnostic {
                        code: "RESOURCE_CONTROL_BUDGET_MISMATCH".to_string(),
                        activity_id: act_id.clone(),
                        phase: phase.to_string(),
                        message: format!(
                            "Activity '{act_id}' ({phase}) control budget ({} {}) disagrees with resource detail sum ({} {}); variance = {} (counted once under {:?})",
                            ctrl_money.amount,
                            ctrl_money.currency,
                            detail_in_ctrl_curr,
                            ctrl_money.currency,
                            variance,
                            policy
                        ),
                    });

                    match policy {
                        CostCompositionPolicy::StrictReconciliation => {
                            Err(BudgetError::ControlDetailMismatch {
                                activity_id: act_id.clone(),
                                phase: phase.to_string(),
                                reason: format!(
                                    "control {} {} vs resource detail {} {}",
                                    ctrl_money.amount,
                                    ctrl_money.currency,
                                    detail_in_ctrl_curr,
                                    ctrl_money.currency
                                ),
                            })
                        }
                        CostCompositionPolicy::ResourceDetailTakesPrecedence => Ok((
                            res_detail.clone(),
                            ActivityCostBasis::ResourceDetailWithControlVariance,
                        )),
                        CostCompositionPolicy::ActivityControlTakesPrecedence => {
                            let mut ctrl_bucket = CostBucketSummary::empty_complete();
                            ctrl_bucket.add_known_money(ctrl_money)?;
                            Ok((
                                ctrl_bucket,
                                ActivityCostBasis::ActivityControlWithResourceVariance,
                            ))
                        }
                    }
                }
                None => {
                    diagnostics.push(BudgetDiagnostic {
                        code: "AMBIGUOUS_MULTI_CURRENCY_CONTROL_RECONCILIATION".to_string(),
                        activity_id: act_id.clone(),
                        phase: phase.to_string(),
                        message: format!(
                            "Activity '{act_id}' ({phase}) resource currencies cannot be reconciled into control currency '{}' without applicable FX rates",
                            ctrl_money.currency
                        ),
                    });
                    match policy {
                        CostCompositionPolicy::ActivityControlTakesPrecedence => {
                            let mut ctrl_bucket = CostBucketSummary::empty_complete();
                            ctrl_bucket.add_known_money(ctrl_money)?;
                            Ok((
                                ctrl_bucket,
                                ActivityCostBasis::ActivityControlWithResourceVariance,
                            ))
                        }
                        _ => Ok((
                            res_detail.clone(),
                            ActivityCostBasis::ResourceDetailWithControlVariance,
                        )),
                    }
                }
            }
        }
    }
}

fn compare_control_vs_detail(
    ctrl: &Money,
    detail: &CostBucketSummary,
    fx: Option<&FxConverter>,
) -> Result<Option<ExactDecimal>, BudgetError> {
    if detail.known_totals_by_currency.is_empty() {
        return Ok(Some(ExactDecimal::ZERO));
    }
    if detail.known_totals_by_currency.len() == 1 {
        if let Some(&amt) = detail.known_totals_by_currency.get(&ctrl.currency) {
            return Ok(Some(amt));
        }
    }
    if let Some(converter) = fx {
        match detail.convert_to_currency(converter, &ctrl.currency) {
            Ok(conv) => return Ok(Some(conv.known_subtotal)),
            Err(FxError::MissingExchangeRate { .. }) => return Ok(None),
            Err(err) => return Err(BudgetError::Fx(err)),
        }
    }
    Ok(None)
}
