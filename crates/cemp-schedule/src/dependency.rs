//! Logical activity dependency definitions and lag calendar basis.

use crate::ids::{ActivityId, CalendarId, DependencyId, ProjectId};
use crate::schema::ExtensionMap;
use crate::time::SignedDuration;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Canonical precedence relationship type between predecessor and successor activities.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RelationshipType {
    /// Finish to Start (`FS`)
    Fs,
    /// Start to Start (`SS`)
    Ss,
    /// Finish to Finish (`FF`)
    Ff,
    /// Start to Finish (`SF`)
    Sf,
}

/// Calendar basis governing how dependency lag or lead is measured in M7.2.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "basis", content = "calendar_id", rename_all = "snake_case")]
pub enum LagCalendarBasis {
    /// Use the predecessor activity's calendar.
    PredecessorCalendar,
    /// Use the successor activity's calendar.
    SuccessorCalendar,
    /// Use the project default calendar.
    ProjectDefaultCalendar,
    /// Use a continuous 24-hour / 7-day calendar (calendar time).
    TwentyFourHourCalendar,
    /// Use an explicitly referenced calendar ID.
    ExplicitCalendar(CalendarId),
}

/// Directed logical link between a predecessor activity and a successor activity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    pub dependency_id: DependencyId,
    pub project_id: ProjectId,
    pub predecessor_activity_id: ActivityId,
    pub successor_activity_id: ActivityId,
    pub relationship_type: RelationshipType,
    /// Signed integer duration in canonical seconds (`> 0` lag, `< 0` lead, `0` none).
    pub lag: SignedDuration,
    pub lag_calendar_basis: LagCalendarBasis,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}
