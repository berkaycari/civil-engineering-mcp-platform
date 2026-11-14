//! Vendor-neutral working calendar definitions, holidays, and exceptions.
//!
//! Calendars define working days, intra-day working intervals, public holidays,
//! exceptional non-working days, and special working exceptions independently of
//! Primavera P6 or Microsoft Project calendar representations.
//!
//! Working-time arithmetic (forward/backward date stepping) belongs to M7.2 and
//! is intentionally excluded from this domain definition module.

use crate::ids::{CalendarId, ProjectId};
use crate::schema::ExtensionMap;
use crate::time::{CalendarDate, TimeOfDay, TimeZoneId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Classification of a schedule calendar's intended scope.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CalendarType {
    /// Enterprise/global baseline calendar.
    Global,
    /// Project-scoped calendar (including default project calendar).
    Project,
    /// Resource-specific working calendar.
    Resource,
    /// Activity-specific calendar override.
    ActivitySpecific,
}

/// Day of week in canonical Monday-through-Sunday order.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    /// All seven days of the week in deterministic Monday..=Sunday order.
    pub const ALL: [Self; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];
}

/// Contiguous working time span within a single calendar day (`start < end`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct WorkingInterval {
    pub start: TimeOfDay,
    pub end: TimeOfDay,
}

impl WorkingInterval {
    /// Creates a working interval (`start` must be strictly earlier than `end`).
    pub fn new(start: TimeOfDay, end: TimeOfDay) -> Self {
        Self { start, end }
    }
}

/// Working pattern for one weekday in a default weekly calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaySchedule {
    pub is_working: bool,
    #[serde(default)]
    pub intervals: Vec<WorkingInterval>,
}

impl DaySchedule {
    /// Creates a working day with explicit intra-day intervals.
    pub fn working(intervals: Vec<WorkingInterval>) -> Self {
        Self {
            is_working: true,
            intervals,
        }
    }

    /// Creates a non-working day with empty intervals.
    pub fn non_working() -> Self {
        Self {
            is_working: false,
            intervals: Vec::new(),
        }
    }
}

/// Default 7-day weekly pattern mapping each [`Weekday`] to its [`DaySchedule`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkingWeek {
    pub days: BTreeMap<Weekday, DaySchedule>,
}

impl WorkingWeek {
    /// Creates a working week directly from an explicit weekday map.
    pub fn from_days(days: BTreeMap<Weekday, DaySchedule>) -> Self {
        Self { days }
    }

    /// Standard 5-day Monday–Friday workweek using the supplied shift intervals.
    pub fn five_day_mon_fri(workday_intervals: Vec<WorkingInterval>) -> Self {
        Self::from_working_days(
            &[
                Weekday::Monday,
                Weekday::Tuesday,
                Weekday::Wednesday,
                Weekday::Thursday,
                Weekday::Friday,
            ],
            workday_intervals,
        )
    }

    /// 6-day Monday–Saturday workweek using the supplied shift intervals.
    pub fn six_day_mon_sat(workday_intervals: Vec<WorkingInterval>) -> Self {
        Self::from_working_days(
            &[
                Weekday::Monday,
                Weekday::Tuesday,
                Weekday::Wednesday,
                Weekday::Thursday,
                Weekday::Friday,
                Weekday::Saturday,
            ],
            workday_intervals,
        )
    }

    /// 7-day continuous workweek using the supplied shift intervals.
    pub fn seven_day(workday_intervals: Vec<WorkingInterval>) -> Self {
        Self::from_working_days(&Weekday::ALL, workday_intervals)
    }

    /// Builds a 7-day pattern where the listed weekdays share `workday_intervals`.
    pub fn from_working_days(
        working_weekdays: &[Weekday],
        workday_intervals: Vec<WorkingInterval>,
    ) -> Self {
        let mut days = BTreeMap::new();
        for day in Weekday::ALL {
            if working_weekdays.contains(&day) {
                days.insert(day, DaySchedule::working(workday_intervals.clone()));
            } else {
                days.insert(day, DaySchedule::non_working());
            }
        }
        Self { days }
    }
}

/// Named public or contractual holiday entry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HolidayDefinition {
    pub date: CalendarDate,
    pub name: String,
    #[serde(default)]
    pub is_recurring_annual: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Nature of a calendar date exception.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CalendarExceptionKind {
    /// Exceptional working day (for example a makeup Saturday or extended shift).
    Working,
    /// Exceptional non-working day (for example site shutdown or weather stop).
    NonWorking,
}

/// Date-bounded exception overriding the default working week or holidays.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalendarException {
    pub start_date: CalendarDate,
    pub end_date: CalendarDate,
    pub kind: CalendarExceptionKind,
    #[serde(default)]
    pub intervals: Vec<WorkingInterval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Vendor-neutral schedule calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Calendar {
    pub calendar_id: CalendarId,
    pub project_id: ProjectId,
    pub name: String,
    pub calendar_type: CalendarType,
    pub time_zone: TimeZoneId,
    pub default_working_week: WorkingWeek,
    #[serde(default)]
    pub holidays: Vec<HolidayDefinition>,
    #[serde(default)]
    pub exceptions: Vec<CalendarException>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}
