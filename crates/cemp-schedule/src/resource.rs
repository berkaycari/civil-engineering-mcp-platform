//! Vendor-neutral resource definitions and activity resource assignments.

use crate::cost::{CostAmount, CurrencyCode, ExactDecimal};
use crate::ids::{
    ActivityId, CalendarId, CostAccountId, ProjectId, ResourceAssignmentId, ResourceId,
};
use crate::schema::ExtensionMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Resource category in construction scheduling.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ResourceType {
    Labor,
    Equipment,
    Material,
    Other,
}

/// Explicit unit of measure for resource quantities and unit costs.
///
/// Quantities are never implicitly assumed to be hours or person-days.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "kind", content = "unit", rename_all = "snake_case")]
pub enum ResourceUnit {
    Hours,
    PersonDays,
    EquipmentHours,
    Days,
    CubicMeters,
    SquareMeters,
    LinearMeters,
    Kilograms,
    Tonnes,
    Each,
    LumpSum,
    Custom(String),
}

impl ResourceUnit {
    /// Returns `true` when custom unit identifiers are non-empty and trimmed.
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Custom(s) => !s.trim().is_empty() && s == s.trim(),
            _ => true,
        }
    }
}

/// Project resource defined independently from schedule activities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Resource {
    pub resource_id: ResourceId,
    pub project_id: ProjectId,
    pub resource_code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub resource_type: ResourceType,
    pub unit_of_measure: ResourceUnit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_calendar_id: Option<CalendarId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_currency: Option<CurrencyCode>,
    pub unit_cost: CostAmount,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

/// Assignment linking a [`Resource`] to an [`Activity`] with explicit quantities and costs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourceAssignment {
    pub resource_assignment_id: ResourceAssignmentId,
    pub project_id: ProjectId,
    pub activity_id: ActivityId,
    pub resource_id: ResourceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account_id: Option<CostAccountId>,
    pub unit_of_measure: ResourceUnit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_quantity: Option<ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_quantity: Option<ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_quantity: Option<ExactDecimal>,
    pub planned_cost: CostAmount,
    pub actual_cost: CostAmount,
    pub remaining_cost: CostAmount,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}
