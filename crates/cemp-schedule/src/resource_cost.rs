//! Resource assignment cost evaluation with explicit unit compatibility and provenance.
//!
//! Evaluates planned, actual, and remaining monetary costs for each
//! [`ResourceAssignment`] paired with its [`Resource`], distinguishing explicit
//! assignment costs, `quantity * unit_cost` derivations, known zero costs,
//! and unknown costs.

use crate::cost::{CostAmount, CostError, ExactDecimal, Money};
use crate::ids::{ActivityId, CostAccountId, ResourceAssignmentId, ResourceId};
use crate::resource::{Resource, ResourceAssignment, ResourceType, ResourceUnit};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Policy governing derived actual resource costs when explicit `actual_cost` is unknown.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ActualRateAssumptionPolicy {
    /// Derives `actual_quantity * resource.unit_cost` when explicit `actual_cost` is
    /// missing, attaching a mandatory audit warning noting the static unit-cost assumption.
    AllowStaticResourceRateWithAudit,
    /// Requires explicit `assignment.actual_cost` when actual unit rates are not separately
    /// time-phased; leaves derived actual cost as `CostAmount::Unknown`.
    RequireExplicitActualCost,
}

/// Errors emitted when validating resource-cost inputs.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ResourceCostError {
    #[error(transparent)]
    Cost(#[from] CostError),
    #[error("Duplicate resource_id '{resource_id}'")]
    DuplicateResource { resource_id: ResourceId },
    #[error("Duplicate resource_assignment_id '{assignment_id}'")]
    DuplicateAssignment { assignment_id: ResourceAssignmentId },
    #[error("Assignment '{assignment_id}' references missing resource '{resource_id}'")]
    MissingResource {
        assignment_id: ResourceAssignmentId,
        resource_id: ResourceId,
    },
    #[error("Negative resource quantity '{quantity}' on assignment '{assignment_id}'")]
    NegativeQuantity {
        assignment_id: ResourceAssignmentId,
        quantity: String,
    },
}

/// Provenance explaining how a resource cost component (`planned`/`actual`/`remaining`) was obtained.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CostComponentSource {
    ExplicitAssignmentCost,
    QuantityTimesUnitCost,
    QuantityTimesUnitCostWithStaticRateAudit,
    Unknown,
}

/// Structured observation emitted while evaluating a resource assignment cost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourceCostDiagnostic {
    pub code: String,
    pub assignment_id: ResourceAssignmentId,
    pub resource_id: ResourceId,
    pub activity_id: ActivityId,
    pub message: String,
}

/// Evaluated planned, actual, and remaining cost bundle for one [`ResourceAssignment`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvaluatedAssignmentCost {
    pub resource_assignment_id: ResourceAssignmentId,
    pub activity_id: ActivityId,
    pub resource_id: ResourceId,
    pub resource_type: ResourceType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account_id: Option<CostAccountId>,
    pub unit_of_measure: ResourceUnit,
    pub planned: CostAmount,
    pub planned_source: CostComponentSource,
    pub actual: CostAmount,
    pub actual_source: CostComponentSource,
    pub remaining: CostAmount,
    pub remaining_source: CostComponentSource,
}

/// Deterministic trace conversion factor from `assignment_unit` to `resource_unit`.
///
/// Only strictly universal SI unit conversions (`Kilograms <-> Tonnes`) are supported;
/// time-shift conversions (`Hours` vs `PersonDays`/`Days`) are never guessed implicitly.
pub fn traceable_unit_conversion_factor(
    assignment_unit: &ResourceUnit,
    resource_unit: &ResourceUnit,
) -> Option<ExactDecimal> {
    if assignment_unit == resource_unit {
        return Some(ExactDecimal::ONE);
    }
    match (assignment_unit, resource_unit) {
        (ResourceUnit::Kilograms, ResourceUnit::Tonnes) => {
            Some(ExactDecimal::parse("0.001").expect("0.001 is valid"))
        }
        (ResourceUnit::Tonnes, ResourceUnit::Kilograms) => Some(ExactDecimal::from_i64(1_000)),
        _ => None,
    }
}

/// Evaluates all `assignments` against `resources` without modifying or dropping items.
pub fn evaluate_resource_assignments(
    resources: &[Resource],
    assignments: &[ResourceAssignment],
    actual_rate_policy: ActualRateAssumptionPolicy,
) -> Result<(Vec<EvaluatedAssignmentCost>, Vec<ResourceCostDiagnostic>), ResourceCostError> {
    let mut resource_map: BTreeMap<ResourceId, &Resource> = BTreeMap::new();
    for res in resources {
        if resource_map.insert(res.resource_id.clone(), res).is_some() {
            return Err(ResourceCostError::DuplicateResource {
                resource_id: res.resource_id.clone(),
            });
        }
    }

    let mut seen_assignments: BTreeMap<ResourceAssignmentId, ()> = BTreeMap::new();
    let mut sorted_assignments: Vec<&ResourceAssignment> = assignments.iter().collect();
    sorted_assignments.sort_by(|a, b| a.resource_assignment_id.cmp(&b.resource_assignment_id));

    let mut evaluated = Vec::with_capacity(sorted_assignments.len());
    let mut diagnostics = Vec::new();

    for asn in sorted_assignments {
        if seen_assignments
            .insert(asn.resource_assignment_id.clone(), ())
            .is_some()
        {
            return Err(ResourceCostError::DuplicateAssignment {
                assignment_id: asn.resource_assignment_id.clone(),
            });
        }

        let res = resource_map.get(&asn.resource_id).ok_or_else(|| {
            ResourceCostError::MissingResource {
                assignment_id: asn.resource_assignment_id.clone(),
                resource_id: asn.resource_id.clone(),
            }
        })?;

        let unit_factor =
            traceable_unit_conversion_factor(&asn.unit_of_measure, &res.unit_of_measure);

        let (planned, planned_source) = evaluate_component(
            "planned",
            &asn.planned_cost,
            asn.planned_quantity,
            res,
            asn,
            unit_factor,
            false,
            &mut diagnostics,
        )?;

        let (actual, actual_source) = match actual_rate_policy {
            ActualRateAssumptionPolicy::RequireExplicitActualCost => {
                if let CostAmount::Known(m) = &asn.actual_cost {
                    (
                        CostAmount::Known(m.clone()),
                        CostComponentSource::ExplicitAssignmentCost,
                    )
                } else {
                    diagnostics.push(ResourceCostDiagnostic {
                        code: "ACTUAL_COST_REQUIRES_EXPLICIT_VALUE".to_string(),
                        assignment_id: asn.resource_assignment_id.clone(),
                        resource_id: res.resource_id.clone(),
                        activity_id: asn.activity_id.clone(),
                        message:
                            "Actual cost is unknown and historical unit-rate derivation is disabled"
                                .to_string(),
                    });
                    (
                        CostAmount::unknown_with_reason(
                            "Actual cost missing under RequireExplicitActualCost policy",
                        ),
                        CostComponentSource::Unknown,
                    )
                }
            }
            ActualRateAssumptionPolicy::AllowStaticResourceRateWithAudit => evaluate_component(
                "actual",
                &asn.actual_cost,
                asn.actual_quantity,
                res,
                asn,
                unit_factor,
                true,
                &mut diagnostics,
            )?,
        };

        let (remaining, remaining_source) = evaluate_component(
            "remaining",
            &asn.remaining_cost,
            asn.remaining_quantity,
            res,
            asn,
            unit_factor,
            false,
            &mut diagnostics,
        )?;

        evaluated.push(EvaluatedAssignmentCost {
            resource_assignment_id: asn.resource_assignment_id.clone(),
            activity_id: asn.activity_id.clone(),
            resource_id: res.resource_id.clone(),
            resource_type: res.resource_type,
            cost_account_id: asn.cost_account_id.clone(),
            unit_of_measure: asn.unit_of_measure.clone(),
            planned,
            planned_source,
            actual,
            actual_source,
            remaining,
            remaining_source,
        });
    }

    Ok((evaluated, diagnostics))
}

#[allow(clippy::too_many_arguments)]
fn evaluate_component(
    phase: &str,
    explicit: &CostAmount,
    quantity: Option<ExactDecimal>,
    res: &Resource,
    asn: &ResourceAssignment,
    unit_factor: Option<ExactDecimal>,
    is_actual_static_audit: bool,
    diagnostics: &mut Vec<ResourceCostDiagnostic>,
) -> Result<(CostAmount, CostComponentSource), ResourceCostError> {
    if let Some(q) = quantity {
        if q.is_negative() {
            return Err(ResourceCostError::NegativeQuantity {
                assignment_id: asn.resource_assignment_id.clone(),
                quantity: q.to_string(),
            });
        }
    }

    if let CostAmount::Known(explicit_money) = explicit {
        // Optional consistency diagnostic when quantity * unit_cost is also computable.
        if let (Some(q), CostAmount::Known(unit_m), Some(factor)) =
            (quantity, &res.unit_cost, unit_factor)
        {
            if unit_m.currency == explicit_money.currency {
                let converted_q = q.checked_mul(factor)?;
                let derived = converted_q.checked_mul(unit_m.amount)?;
                if derived != explicit_money.amount {
                    diagnostics.push(ResourceCostDiagnostic {
                        code: "ASSIGNMENT_EXPLICIT_VS_DERIVED_MISMATCH".to_string(),
                        assignment_id: asn.resource_assignment_id.clone(),
                        resource_id: res.resource_id.clone(),
                        activity_id: asn.activity_id.clone(),
                        message: format!(
                            "{phase} explicit cost {} disagrees with quantity * unit_cost {}; explicit cost retained",
                            explicit_money.amount, derived
                        ),
                    });
                }
            }
        }
        return Ok((
            CostAmount::Known(explicit_money.clone()),
            CostComponentSource::ExplicitAssignmentCost,
        ));
    }

    let Some(q) = quantity else {
        diagnostics.push(ResourceCostDiagnostic {
            code: format!("MISSING_{}_QUANTITY", phase.to_ascii_uppercase()),
            assignment_id: asn.resource_assignment_id.clone(),
            resource_id: res.resource_id.clone(),
            activity_id: asn.activity_id.clone(),
            message: format!(
                "Cannot derive {phase} cost: assignment has unknown cost and missing {phase}_quantity"
            ),
        });
        return Ok((
            CostAmount::unknown_with_reason(format!("Missing {phase}_quantity")),
            CostComponentSource::Unknown,
        ));
    };

    let Some(factor) = unit_factor else {
        diagnostics.push(ResourceCostDiagnostic {
            code: "INCOMPATIBLE_RESOURCE_UNIT".to_string(),
            assignment_id: asn.resource_assignment_id.clone(),
            resource_id: res.resource_id.clone(),
            activity_id: asn.activity_id.clone(),
            message: format!(
                "Cannot convert assignment unit {:?} to resource unit {:?} without an explicit ratio",
                asn.unit_of_measure, res.unit_of_measure
            ),
        });
        return Ok((
            CostAmount::unknown_with_reason(format!(
                "Incompatible unit {:?} vs {:?}",
                asn.unit_of_measure, res.unit_of_measure
            )),
            CostComponentSource::Unknown,
        ));
    };

    let CostAmount::Known(unit_money) = &res.unit_cost else {
        diagnostics.push(ResourceCostDiagnostic {
            code: "MISSING_RESOURCE_UNIT_COST".to_string(),
            assignment_id: asn.resource_assignment_id.clone(),
            resource_id: res.resource_id.clone(),
            activity_id: asn.activity_id.clone(),
            message: format!(
                "Cannot derive {phase} cost: resource '{}' unit_cost is unknown",
                res.resource_id
            ),
        });
        return Ok((
            CostAmount::unknown_with_reason(format!(
                "Resource '{}' unit_cost is unknown",
                res.resource_id
            )),
            CostComponentSource::Unknown,
        ));
    };

    let converted_q = q.checked_mul(factor)?;
    let amount = converted_q.checked_mul(unit_money.amount)?;
    let money = Money::new(amount, unit_money.currency.clone());

    let source = if is_actual_static_audit {
        diagnostics.push(ResourceCostDiagnostic {
            code: "ACTUAL_DERIVED_FROM_STATIC_UNIT_COST".to_string(),
            assignment_id: asn.resource_assignment_id.clone(),
            resource_id: res.resource_id.clone(),
            activity_id: asn.activity_id.clone(),
            message: format!(
                "Derived actual cost {} {} using current resource unit_cost {} (static-rate assumption)",
                money.amount, money.currency, unit_money.amount
            ),
        });
        CostComponentSource::QuantityTimesUnitCostWithStaticRateAudit
    } else {
        CostComponentSource::QuantityTimesUnitCost
    };

    Ok((CostAmount::Known(money), source))
}
