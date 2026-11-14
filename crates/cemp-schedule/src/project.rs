//! Vendor-neutral schedule project entity and scheduling mode configuration.

use crate::cost::CurrencyCode;
use crate::ids::{CalendarId, ProjectId};
use crate::schema::ExtensionMap;
use crate::time::{ScheduleDateTime, TimeZoneId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// High-level scheduling mode configured on the project.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleMode {
    /// Schedule forward from `project_start` (default CPM convention).
    ForwardFromStart,
    /// Schedule backward from an imposed `planned_project_finish`.
    BackwardFromFinish,
    /// Progress-aware retained logic mode.
    RetainedLogic,
    /// Progress override mode.
    ProgressOverride,
    /// Manual / unscheduled data capture mode.
    Manual,
}

/// Canonical vendor-neutral construction scheduling project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub project_id: ProjectId,
    pub project_code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional project start date/time; missing dates are never silently invented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_start: Option<ScheduleDateTime>,
    /// Optional planned/contractual project finish; never silently defaulted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_project_finish: Option<ScheduleDateTime>,
    /// Optional status / data date for progress-based scheduling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_date: Option<ScheduleDateTime>,
    /// Default calendar applied when an activity does not specify its own calendar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_calendar_id: Option<CalendarId>,
    pub base_currency: CurrencyCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<TimeZoneId>,
    pub schedule_mode: ScheduleMode,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}
