//! Vendor-neutral schedule constraint definitions.

use crate::ids::{ActivityId, ConstraintId, ProjectId};
use crate::time::ScheduleDateTime;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Scheduling constraint type.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintType {
    AsSoonAsPossible,
    AsLateAsPossible,
    StartOn,
    StartOnOrAfter,
    StartOnOrBefore,
    FinishOn,
    FinishOnOrAfter,
    FinishOnOrBefore,
    MandatoryStart,
    MandatoryFinish,
}

impl ConstraintType {
    /// Returns `true` if this constraint type requires an explicit `constraint_date`.
    pub const fn requires_date(self) -> bool {
        !matches!(self, Self::AsSoonAsPossible | Self::AsLateAsPossible)
    }

    /// Returns `true` if this constraint type is inherently mandatory/hard.
    pub const fn is_mandatory(self) -> bool {
        matches!(self, Self::MandatoryStart | Self::MandatoryFinish)
    }
}

/// Distinguishes hard contractual/mandatory constraints from preferred targets.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintStrength {
    Hard,
    PreferredTarget,
}

/// Target entity to which a [`ScheduleConstraint`] applies.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "scope", content = "id", rename_all = "snake_case")]
pub enum ConstraintScope {
    Activity(ActivityId),
    Project(ProjectId),
}

/// Vendor-neutral schedule constraint record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleConstraint {
    pub constraint_id: ConstraintId,
    pub project_id: ProjectId,
    pub scope: ConstraintScope,
    pub constraint_type: ConstraintType,
    pub strength: ConstraintStrength,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint_date: Option<ScheduleDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
}
