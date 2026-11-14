//! Vendor-neutral construction schedule activity entity and status/type enums.

use crate::cost::{CostAmount, ExactDecimal};
use crate::ids::{ActivityId, CalendarId, CostAccountId, ProjectId, WbsId};
use crate::schema::{ExtensionMap, SourceProvenance};
use crate::time::{ScheduleDateTime, ScheduleDuration};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Classification of activity scheduling behavior.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ActivityType {
    /// Duration driven by the activity's own calendar.
    TaskDependent,
    /// Duration driven by assigned resource calendars.
    ResourceDependent,
    /// Zero-duration milestone representing a start event.
    StartMilestone,
    /// Zero-duration milestone representing a finish event.
    FinishMilestone,
    /// Span-of-support activity spanning predecessor/successor boundaries.
    LevelOfEffort,
    /// Summary rollup spanning a WBS subtree.
    WbsSummary,
}

impl ActivityType {
    /// Returns `true` if this activity type represents a zero-duration milestone.
    pub const fn is_milestone(self) -> bool {
        matches!(self, Self::StartMilestone | Self::FinishMilestone)
    }
}

/// Basis used for interpreting an activity's completion percentage.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PercentCompleteType {
    Duration,
    Physical,
    Units,
}

/// Execution progress state of an activity.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ActivityStatus {
    NotStarted,
    InProgress,
    Completed,
    Suspended,
}

/// Exact decimal completion percentage (`0` to `100` inclusive when valid).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct PercentComplete(pub ExactDecimal);

impl PercentComplete {
    /// Zero percent (`0`).
    pub const ZERO: Self = Self(ExactDecimal::ZERO);

    /// Constructs a percentage from a whole integer `0..=100` (unvalidated integers outside range
    /// can be caught by [`Self::validate`]).
    pub const fn from_integer(percent: i64) -> Self {
        Self(ExactDecimal::from_i64(percent))
    }

    /// Parses a decimal percentage string such as `"50"` or `"33.25"`.
    pub fn parse(raw: &str) -> Result<Self, crate::cost::CostError> {
        Ok(Self(ExactDecimal::parse(raw)?))
    }

    /// Validates that the completion percentage lies within `[0, 100]`.
    pub fn is_within_bounds(self) -> bool {
        let hundred = ExactDecimal::from_i64(100);
        self.0 >= ExactDecimal::ZERO && self.0 <= hundred
    }
}

/// Canonical vendor-neutral construction schedule activity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    pub activity_id: ActivityId,
    pub project_id: ProjectId,
    pub activity_code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_id: Option<WbsId>,
    pub activity_type: ActivityType,
    pub original_duration: ScheduleDuration,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_duration: Option<ScheduleDuration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_duration: Option<ScheduleDuration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_start: Option<ScheduleDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_finish: Option<ScheduleDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_start: Option<ScheduleDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_finish: Option<ScheduleDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent_complete: Option<PercentComplete>,
    pub percent_complete_type: PercentCompleteType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_id: Option<CalendarId>,
    pub budgeted_cost: CostAmount,
    pub actual_cost: CostAmount,
    pub remaining_cost: CostAmount,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account_id: Option<CostAccountId>,
    pub status: ActivityStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_provenance: Option<SourceProvenance>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}
