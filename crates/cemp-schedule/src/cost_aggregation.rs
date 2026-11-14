//! Deterministic multi-level budget aggregation, variances, and reconciliation.
//!
//! Aggregates composed non-double-counted activity costs across Project,
//! hierarchical WBS, Resource, ResourceType, CostAccount, and Currency dimensions
//! without silently mixing currencies or treating unknown costs as zero.
//!
//! ## Variance Sign Convention
//!
//! - `budget_vs_actual_variance = planned - actual` (`> 0` underrun, `< 0` overrun)
//! - `budget_vs_forecast_variance = planned - (actual + remaining)` (`> 0` projected savings, `< 0` projected overrun)
//! - `remaining_vs_budget_balance = planned - remaining`

use crate::budget_engine::{
    ActivityCostComposition, ComposedProjectCosts, ConvertedBucketTotal, CostBucketSummary,
};
use crate::cost::{CostAmount, CostError, CurrencyCode, ExactDecimal};
use crate::fx::{FxConverter, FxError};
use crate::ids::{ActivityId, CostAccountId, ResourceId, WbsId};
use crate::resource::ResourceType;
use crate::resource_cost::EvaluatedAssignmentCost;
use crate::schema::ScheduleModel;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Errors raised while building cost aggregations.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum CostAggregationError {
    #[error(transparent)]
    Cost(#[from] CostError),
    #[error(transparent)]
    Fx(#[from] FxError),
    #[error("Duplicate WBS id '{wbs_id}'")]
    DuplicateWbs { wbs_id: WbsId },
    #[error("Activity '{activity_id}' references missing WBS '{wbs_id}'")]
    MissingWbsReference {
        activity_id: ActivityId,
        wbs_id: WbsId,
    },
    #[error("Circular WBS hierarchy detected involving '{wbs_id}'")]
    CircularWbs { wbs_id: WbsId },
    #[error("WBS node '{wbs_id}' references missing parent WBS '{parent_wbs_id}'")]
    MissingWbsParent { wbs_id: WbsId, parent_wbs_id: WbsId },
}

/// Complete three-phase (`planned`, `actual`, `remaining`) cost accumulator + variances.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhaseCostTotals {
    pub planned: CostBucketSummary,
    pub actual: CostBucketSummary,
    pub remaining: CostBucketSummary,
    /// `planned - actual` by currency (populated for currencies when both planned & actual are complete).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub budget_vs_actual_variance: BTreeMap<CurrencyCode, ExactDecimal>,
    /// `planned - (actual + remaining)` by currency (populated when all three phases are complete).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub budget_vs_forecast_variance: BTreeMap<CurrencyCode, ExactDecimal>,
    /// `planned - remaining` by currency (populated when planned & remaining are complete).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub remaining_vs_budget_balance: BTreeMap<CurrencyCode, ExactDecimal>,
}

impl PhaseCostTotals {
    /// Creates empty complete phase totals.
    pub fn empty() -> Self {
        Self {
            planned: CostBucketSummary::empty_complete(),
            actual: CostBucketSummary::empty_complete(),
            remaining: CostBucketSummary::empty_complete(),
            budget_vs_actual_variance: BTreeMap::new(),
            budget_vs_forecast_variance: BTreeMap::new(),
            remaining_vs_budget_balance: BTreeMap::new(),
        }
    }

    /// Merges `other` into `self` and refreshes variances.
    pub fn merge_from(&mut self, other: &Self) -> Result<(), CostError> {
        self.planned.merge_from(&other.planned)?;
        self.actual.merge_from(&other.actual)?;
        self.remaining.merge_from(&other.remaining)?;
        self.recompute_variances()?;
        Ok(())
    }

    /// Recomputes deterministic per-currency variances wherever completeness holds.
    pub fn recompute_variances(&mut self) -> Result<(), CostError> {
        self.budget_vs_actual_variance.clear();
        self.budget_vs_forecast_variance.clear();
        self.remaining_vs_budget_balance.clear();

        let all_currencies: BTreeSet<CurrencyCode> = self
            .planned
            .known_totals_by_currency
            .keys()
            .chain(self.actual.known_totals_by_currency.keys())
            .chain(self.remaining.known_totals_by_currency.keys())
            .cloned()
            .collect();

        for curr in all_currencies {
            let p = self
                .planned
                .known_totals_by_currency
                .get(&curr)
                .copied()
                .unwrap_or(ExactDecimal::ZERO);
            let a = self
                .actual
                .known_totals_by_currency
                .get(&curr)
                .copied()
                .unwrap_or(ExactDecimal::ZERO);
            let r = self
                .remaining
                .known_totals_by_currency
                .get(&curr)
                .copied()
                .unwrap_or(ExactDecimal::ZERO);

            if self.planned.is_complete && self.actual.is_complete {
                self.budget_vs_actual_variance
                    .insert(curr.clone(), p.checked_sub(a)?);
            }
            if self.planned.is_complete && self.remaining.is_complete {
                self.remaining_vs_budget_balance
                    .insert(curr.clone(), p.checked_sub(r)?);
            }
            if self.planned.is_complete && self.actual.is_complete && self.remaining.is_complete {
                let eac = a.checked_add(r)?;
                self.budget_vs_forecast_variance
                    .insert(curr, p.checked_sub(eac)?);
            }
        }
        Ok(())
    }
}

/// Aggregated cost rollup for one [`WbsElement`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WbsCostRollup {
    pub wbs_id: WbsId,
    pub wbs_code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_wbs_id: Option<WbsId>,
    pub direct_activity_count: usize,
    pub total_activity_count: usize,
    pub direct_totals: PhaseCostTotals,
    pub rolled_up_totals: PhaseCostTotals,
}

/// Optional base-currency consolidation converted via [`FxConverter`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BaseCurrencyConsolidation {
    pub base_currency: CurrencyCode,
    pub planned: ConvertedBucketTotal,
    pub actual: ConvertedBucketTotal,
    pub remaining: ConvertedBucketTotal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_vs_actual_variance: Option<ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_vs_forecast_variance: Option<ExactDecimal>,
}

/// Cross-check comparing raw activity control totals, resource details, effective
/// project totals, and top-level WBS totals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BudgetReconciliationSummary {
    pub activity_control_totals: PhaseCostTotals,
    pub resource_detail_totals: PhaseCostTotals,
    pub effective_project_totals: PhaseCostTotals,
    pub wbs_top_level_plus_unassigned_totals: PhaseCostTotals,
    pub project_matches_wbs_rollup: bool,
}

/// Complete multi-dimensional cost aggregation for a [`ScheduleModel`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostAggregationReport {
    pub project_totals: PhaseCostTotals,
    pub wbs_rollups: BTreeMap<WbsId, WbsCostRollup>,
    pub unassigned_wbs_totals: PhaseCostTotals,
    pub by_activity: BTreeMap<ActivityId, ActivityCostComposition>,
    pub by_resource: BTreeMap<ResourceId, PhaseCostTotals>,
    pub by_resource_type: BTreeMap<ResourceType, PhaseCostTotals>,
    pub by_cost_account: BTreeMap<CostAccountId, PhaseCostTotals>,
    pub unassigned_cost_account_totals: PhaseCostTotals,
    pub by_currency: BTreeMap<CurrencyCode, CurrencySliceSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_currency_consolidation: Option<BaseCurrencyConsolidation>,
    pub reconciliation: BudgetReconciliationSummary,
}

/// Single-currency project slice extracted from [`PhaseCostTotals`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurrencySliceSummary {
    pub currency: CurrencyCode,
    pub planned: ExactDecimal,
    pub planned_complete: bool,
    pub actual: ExactDecimal,
    pub actual_complete: bool,
    pub remaining: ExactDecimal,
    pub remaining_complete: bool,
}

/// Computes deterministic multi-level cost aggregations and reconciliation checks.
pub fn aggregate_project_costs(
    model: &ScheduleModel,
    composed: &ComposedProjectCosts,
    evaluated_assignments: &[EvaluatedAssignmentCost],
    fx: Option<&FxConverter>,
) -> Result<CostAggregationReport, CostAggregationError> {
    let mut project_totals = PhaseCostTotals::empty();
    let mut activity_control_totals = PhaseCostTotals::empty();
    let mut resource_detail_totals = PhaseCostTotals::empty();
    let mut by_cost_account: BTreeMap<CostAccountId, PhaseCostTotals> = BTreeMap::new();
    let mut unassigned_cost_account_totals = PhaseCostTotals::empty();

    // Index assignment evaluations by activity to support account attribution cleanly.
    let mut assigns_by_act: BTreeMap<ActivityId, Vec<&EvaluatedAssignmentCost>> = BTreeMap::new();
    for eval in evaluated_assignments {
        assigns_by_act
            .entry(eval.activity_id.clone())
            .or_default()
            .push(eval);
    }

    // 1. Project totals (strictly once per activity) + raw control & detail ledgers.
    for comp in composed.activities.values() {
        project_totals.planned.merge_from(&comp.planned)?;
        project_totals.actual.merge_from(&comp.actual)?;
        project_totals.remaining.merge_from(&comp.remaining)?;

        add_raw_control_phase(
            &mut activity_control_totals.planned,
            &comp.control_budget,
            "activity",
            comp.activity_id.as_str(),
            "planned",
        )?;
        add_raw_control_phase(
            &mut activity_control_totals.actual,
            &comp.control_actual,
            "activity",
            comp.activity_id.as_str(),
            "actual",
        )?;
        add_raw_control_phase(
            &mut activity_control_totals.remaining,
            &comp.control_remaining,
            "activity",
            comp.activity_id.as_str(),
            "remaining",
        )?;

        resource_detail_totals
            .planned
            .merge_from(&comp.resource_planned_detail)?;
        resource_detail_totals
            .actual
            .merge_from(&comp.resource_actual_detail)?;
        resource_detail_totals
            .remaining
            .merge_from(&comp.resource_remaining_detail)?;

        // Attribute effective cost to CostAccount without double counting.
        if !comp.has_resource_assignments {
            let ca_target = match &comp.cost_account_id {
                Some(id) => by_cost_account
                    .entry(id.clone())
                    .or_insert_with(PhaseCostTotals::empty),
                None => &mut unassigned_cost_account_totals,
            };
            ca_target.planned.merge_from(&comp.planned)?;
            ca_target.actual.merge_from(&comp.actual)?;
            ca_target.remaining.merge_from(&comp.remaining)?;
        } else {
            let act_assigns = assigns_by_act
                .get(&comp.activity_id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            for eval in act_assigns {
                let effective_ca = eval
                    .cost_account_id
                    .as_ref()
                    .or(comp.cost_account_id.as_ref());
                let ca_target = match effective_ca {
                    Some(id) => by_cost_account
                        .entry(id.clone())
                        .or_insert_with(PhaseCostTotals::empty),
                    None => &mut unassigned_cost_account_totals,
                };
                add_raw_control_phase(
                    &mut ca_target.planned,
                    &eval.planned,
                    "resource_assignment",
                    eval.resource_assignment_id.as_str(),
                    "planned",
                )?;
                add_raw_control_phase(
                    &mut ca_target.actual,
                    &eval.actual,
                    "resource_assignment",
                    eval.resource_assignment_id.as_str(),
                    "actual",
                )?;
                add_raw_control_phase(
                    &mut ca_target.remaining,
                    &eval.remaining,
                    "resource_assignment",
                    eval.resource_assignment_id.as_str(),
                    "remaining",
                )?;
            }
        }
    }
    project_totals.recompute_variances()?;
    activity_control_totals.recompute_variances()?;
    resource_detail_totals.recompute_variances()?;
    for ca in by_cost_account.values_mut() {
        ca.recompute_variances()?;
    }
    unassigned_cost_account_totals.recompute_variances()?;

    // 2. Resource & ResourceType aggregations (directly from evaluated assignments, no duplication).
    let mut by_resource: BTreeMap<ResourceId, PhaseCostTotals> = BTreeMap::new();
    let mut by_resource_type: BTreeMap<ResourceType, PhaseCostTotals> = BTreeMap::new();
    for res in &model.resources {
        by_resource
            .entry(res.resource_id.clone())
            .or_insert_with(PhaseCostTotals::empty);
    }
    for eval in evaluated_assignments {
        let r_entry = by_resource
            .entry(eval.resource_id.clone())
            .or_insert_with(PhaseCostTotals::empty);
        add_raw_control_phase(
            &mut r_entry.planned,
            &eval.planned,
            "resource_assignment",
            eval.resource_assignment_id.as_str(),
            "planned",
        )?;
        add_raw_control_phase(
            &mut r_entry.actual,
            &eval.actual,
            "resource_assignment",
            eval.resource_assignment_id.as_str(),
            "actual",
        )?;
        add_raw_control_phase(
            &mut r_entry.remaining,
            &eval.remaining,
            "resource_assignment",
            eval.resource_assignment_id.as_str(),
            "remaining",
        )?;

        let rt_entry = by_resource_type
            .entry(eval.resource_type)
            .or_insert_with(PhaseCostTotals::empty);
        add_raw_control_phase(
            &mut rt_entry.planned,
            &eval.planned,
            "resource_assignment",
            eval.resource_assignment_id.as_str(),
            "planned",
        )?;
        add_raw_control_phase(
            &mut rt_entry.actual,
            &eval.actual,
            "resource_assignment",
            eval.resource_assignment_id.as_str(),
            "actual",
        )?;
        add_raw_control_phase(
            &mut rt_entry.remaining,
            &eval.remaining,
            "resource_assignment",
            eval.resource_assignment_id.as_str(),
            "remaining",
        )?;
    }
    for r in by_resource.values_mut() {
        r.recompute_variances()?;
    }
    for rt in by_resource_type.values_mut() {
        rt.recompute_variances()?;
    }

    // 3. Hierarchical WBS rollup.
    let (wbs_rollups, unassigned_wbs_totals) = compute_wbs_rollups(model, composed)?;

    let mut wbs_top_level_plus_unassigned = PhaseCostTotals::empty();
    for rollup in wbs_rollups.values() {
        if rollup.parent_wbs_id.is_none() {
            wbs_top_level_plus_unassigned.merge_from(&rollup.rolled_up_totals)?;
        }
    }
    wbs_top_level_plus_unassigned.merge_from(&unassigned_wbs_totals)?;

    let project_matches_wbs_rollup = wbs_top_level_plus_unassigned
        .planned
        .known_totals_by_currency
        == project_totals.planned.known_totals_by_currency
        && wbs_top_level_plus_unassigned
            .actual
            .known_totals_by_currency
            == project_totals.actual.known_totals_by_currency
        && wbs_top_level_plus_unassigned
            .remaining
            .known_totals_by_currency
            == project_totals.remaining.known_totals_by_currency
        && wbs_top_level_plus_unassigned.planned.unknown_item_count
            == project_totals.planned.unknown_item_count;

    // 4. Currency slices.
    let all_currencies: BTreeSet<CurrencyCode> = project_totals
        .planned
        .known_totals_by_currency
        .keys()
        .chain(project_totals.actual.known_totals_by_currency.keys())
        .chain(project_totals.remaining.known_totals_by_currency.keys())
        .cloned()
        .collect();
    let mut by_currency = BTreeMap::new();
    for curr in all_currencies {
        by_currency.insert(
            curr.clone(),
            CurrencySliceSummary {
                currency: curr.clone(),
                planned: project_totals
                    .planned
                    .known_totals_by_currency
                    .get(&curr)
                    .copied()
                    .unwrap_or(ExactDecimal::ZERO),
                planned_complete: project_totals.planned.is_complete,
                actual: project_totals
                    .actual
                    .known_totals_by_currency
                    .get(&curr)
                    .copied()
                    .unwrap_or(ExactDecimal::ZERO),
                actual_complete: project_totals.actual.is_complete,
                remaining: project_totals
                    .remaining
                    .known_totals_by_currency
                    .get(&curr)
                    .copied()
                    .unwrap_or(ExactDecimal::ZERO),
                remaining_complete: project_totals.remaining.is_complete,
            },
        );
    }

    // 5. Optional FX consolidation into project.base_currency.
    let base_currency_consolidation = if let Some(converter) = fx {
        let base_curr = &model.project.base_currency;
        let conv_p = project_totals
            .planned
            .convert_to_currency(converter, base_curr)?;
        let conv_a = project_totals
            .actual
            .convert_to_currency(converter, base_curr)?;
        let conv_r = project_totals
            .remaining
            .convert_to_currency(converter, base_curr)?;

        let budget_vs_actual = if conv_p.is_complete && conv_a.is_complete {
            Some(conv_p.known_subtotal.checked_sub(conv_a.known_subtotal)?)
        } else {
            None
        };
        let budget_vs_forecast = if conv_p.is_complete && conv_a.is_complete && conv_r.is_complete {
            let eac = conv_a.known_subtotal.checked_add(conv_r.known_subtotal)?;
            Some(conv_p.known_subtotal.checked_sub(eac)?)
        } else {
            None
        };

        Some(BaseCurrencyConsolidation {
            base_currency: base_curr.clone(),
            planned: conv_p,
            actual: conv_a,
            remaining: conv_r,
            budget_vs_actual_variance: budget_vs_actual,
            budget_vs_forecast_variance: budget_vs_forecast,
        })
    } else {
        None
    };

    Ok(CostAggregationReport {
        project_totals: project_totals.clone(),
        wbs_rollups,
        unassigned_wbs_totals,
        by_activity: composed.activities.clone(),
        by_resource,
        by_resource_type,
        by_cost_account,
        unassigned_cost_account_totals,
        by_currency,
        base_currency_consolidation,
        reconciliation: BudgetReconciliationSummary {
            activity_control_totals,
            resource_detail_totals,
            effective_project_totals: project_totals,
            wbs_top_level_plus_unassigned_totals: wbs_top_level_plus_unassigned,
            project_matches_wbs_rollup,
        },
    })
}

fn compute_wbs_rollups(
    model: &ScheduleModel,
    composed: &ComposedProjectCosts,
) -> Result<(BTreeMap<WbsId, WbsCostRollup>, PhaseCostTotals), CostAggregationError> {
    let mut wbs_nodes = BTreeMap::new();
    for node in &model.wbs {
        if wbs_nodes.insert(node.wbs_id.clone(), node).is_some() {
            return Err(CostAggregationError::DuplicateWbs {
                wbs_id: node.wbs_id.clone(),
            });
        }
    }

    for node in wbs_nodes.values() {
        if let Some(pid) = &node.parent_wbs_id {
            if !wbs_nodes.contains_key(pid) {
                return Err(CostAggregationError::MissingWbsParent {
                    wbs_id: node.wbs_id.clone(),
                    parent_wbs_id: pid.clone(),
                });
            }
        }
    }

    // Cycle check + bottom-up depth ordering.
    let mut children: BTreeMap<WbsId, Vec<WbsId>> = BTreeMap::new();
    for id in wbs_nodes.keys() {
        children.insert(id.clone(), Vec::new());
    }
    for node in wbs_nodes.values() {
        if let Some(pid) = &node.parent_wbs_id {
            children
                .get_mut(pid)
                .expect("parent exists")
                .push(node.wbs_id.clone());
        }
    }

    // Detect cycles by walking ancestors cleanly.
    for id in wbs_nodes.keys() {
        let mut visited = BTreeSet::new();
        let mut cur = Some(id.clone());
        while let Some(wid) = cur {
            if !visited.insert(wid.clone()) {
                return Err(CostAggregationError::CircularWbs { wbs_id: wid });
            }
            cur = wbs_nodes[&wid].parent_wbs_id.clone();
        }
    }

    // Group activities directly into WBS nodes or unassigned bucket.
    let mut direct_totals: BTreeMap<WbsId, PhaseCostTotals> = wbs_nodes
        .keys()
        .map(|id| (id.clone(), PhaseCostTotals::empty()))
        .collect();
    let mut direct_counts: BTreeMap<WbsId, usize> =
        wbs_nodes.keys().map(|id| (id.clone(), 0)).collect();
    let mut unassigned_wbs_totals = PhaseCostTotals::empty();

    for comp in composed.activities.values() {
        if let Some(wid) = &comp.wbs_id {
            if !wbs_nodes.contains_key(wid) {
                return Err(CostAggregationError::MissingWbsReference {
                    activity_id: comp.activity_id.clone(),
                    wbs_id: wid.clone(),
                });
            }
            let entry = direct_totals.get_mut(wid).expect("wbs exists");
            entry.planned.merge_from(&comp.planned)?;
            entry.actual.merge_from(&comp.actual)?;
            entry.remaining.merge_from(&comp.remaining)?;
            *direct_counts.get_mut(wid).expect("count exists") += 1;
        } else {
            unassigned_wbs_totals.planned.merge_from(&comp.planned)?;
            unassigned_wbs_totals.actual.merge_from(&comp.actual)?;
            unassigned_wbs_totals
                .remaining
                .merge_from(&comp.remaining)?;
        }
    }
    for t in direct_totals.values_mut() {
        t.recompute_variances()?;
    }
    unassigned_wbs_totals.recompute_variances()?;

    // Compute bottom-up postorder traversal from roots.
    let mut postorder = Vec::with_capacity(wbs_nodes.len());
    let roots: Vec<WbsId> = wbs_nodes
        .values()
        .filter(|n| n.parent_wbs_id.is_none())
        .map(|n| n.wbs_id.clone())
        .collect();
    for root in roots {
        collect_wbs_postorder(&root, &children, &mut postorder);
    }

    let mut rolled_up: BTreeMap<WbsId, PhaseCostTotals> = direct_totals.clone();
    let mut total_counts = direct_counts.clone();
    for wid in postorder {
        for child in &children[&wid] {
            let child_totals = rolled_up[child].clone();
            let child_cnt = total_counts[child];
            rolled_up
                .get_mut(&wid)
                .expect("wbs rolled up exists")
                .merge_from(&child_totals)?;
            *total_counts.get_mut(&wid).expect("total count exists") += child_cnt;
        }
    }

    let mut out = BTreeMap::new();
    for (wid, node) in wbs_nodes {
        out.insert(
            wid.clone(),
            WbsCostRollup {
                wbs_id: wid.clone(),
                wbs_code: node.wbs_code.clone(),
                name: node.name.clone(),
                parent_wbs_id: node.parent_wbs_id.clone(),
                direct_activity_count: direct_counts[&wid],
                total_activity_count: total_counts[&wid],
                direct_totals: direct_totals.remove(&wid).expect("direct exists"),
                rolled_up_totals: rolled_up.remove(&wid).expect("rolled exists"),
            },
        );
    }

    Ok((out, unassigned_wbs_totals))
}

fn collect_wbs_postorder(
    node: &WbsId,
    children: &BTreeMap<WbsId, Vec<WbsId>>,
    out: &mut Vec<WbsId>,
) {
    if let Some(kids) = children.get(node) {
        for child in kids {
            collect_wbs_postorder(child, children, out);
        }
    }
    out.push(node.clone());
}

fn add_raw_control_phase(
    bucket: &mut CostBucketSummary,
    cost: &CostAmount,
    kind: &str,
    id: &str,
    phase: &str,
) -> Result<(), CostError> {
    match cost {
        CostAmount::Known(m) => bucket.add_known_money(m),
        CostAmount::Unknown { reason } => {
            bucket.record_unknown(crate::budget_engine::UnknownCostRef {
                entity_kind: kind.to_string(),
                entity_id: id.to_string(),
                phase: phase.to_string(),
                reason: reason.clone(),
            });
            Ok(())
        }
    }
}
