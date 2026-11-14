//! Deterministic integer-tick duration and explicit date/time representations.
//!
//! ## Canonical Time Resolution
//!
//! All durations, signed lags/leads, and CPM tick instants use an integer
//! resolution of **1 second per tick** (`i64` seconds):
//!
//! - Sub-day durations (minutes, hours, seconds) are exact without floating-point drift.
//! - Every `HH:MM` and `HH:MM:SS` calendar interval maps losslessly to integer seconds.
//! - `i64` seconds spans roughly +/- 292 billion years, eliminating realistic overflow while
//!   preserving checked arithmetic (`checked_add`, `checked_sub`, `checked_mul`).
//!
//! Calendar days (24h = 86,400 s) are never silently conflated with working days,
//! and no implicit `1 workday = 8 hours` assumption exists anywhere in this module.

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;
use thiserror::Error;

/// Canonical internal tick resolution expressed in seconds per tick (`1 tick = 1 second`).
pub const CANONICAL_TICK_SECONDS: i64 = 1;
/// Seconds in one exact minute.
pub const SECONDS_PER_MINUTE: i64 = 60;
/// Seconds in one exact hour.
pub const SECONDS_PER_HOUR: i64 = 3_600;
/// Seconds in one exact 24-hour calendar day.
pub const SECONDS_PER_CALENDAR_DAY: i64 = 86_400;

/// Errors arising from duration, time-of-day, or date/time construction and conversion.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ScheduleTimeError {
    #[error("Duration cannot be negative: {ticks} ticks")]
    NegativeDuration { ticks: i64 },
    #[error("Integer overflow in duration arithmetic or unit conversion")]
    ArithmeticOverflow,
    #[error("Invalid hours-per-workday specification: {minutes_per_workday} minutes/day")]
    InvalidWorkdayDefinition { minutes_per_workday: u32 },
    #[error("Invalid time of day: {hour:02}:{minute:02}:{second:02}")]
    InvalidTimeOfDay { hour: u8, minute: u8, second: u8 },
    #[error("Invalid time zone identifier: '{0}'")]
    InvalidTimeZone(String),
    #[error("Incompatible date/time representations cannot be directly ordered without calendar/timezone resolution")]
    IncompatibleDateTimeComparison,
}

/// Explicit external duration unit at import/export/API boundaries.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "unit", content = "params", rename_all = "snake_case")]
pub enum DurationUnit {
    /// Exact SI seconds.
    Seconds,
    /// Exact minutes (60 seconds).
    Minutes,
    /// Exact hours (3,600 seconds).
    Hours,
    /// Exact 24-hour calendar days (86,400 seconds). Not equivalent to working days.
    CalendarDays24h,
    /// Explicit workday conversion specifying exact minutes per working day.
    ExplicitWorkdays { minutes_per_workday: u32 },
}

/// Non-negative canonical schedule duration stored in integer seconds (`1 tick = 1 second`).
///
/// Wraps `i64` rather than `u64` so invalid negative values parsed from external
/// payloads are captured deterministically and rejected by [`ScheduleDuration::validate`]
/// or model validation instead of failing ambiguously.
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
#[serde(transparent)]
pub struct ScheduleDuration(i64);

impl ScheduleDuration {
    /// Zero duration (`0` seconds).
    pub const ZERO: Self = Self(0);

    /// Constructs a validated non-negative duration in canonical seconds.
    pub fn from_seconds(seconds: i64) -> Result<Self, ScheduleTimeError> {
        if seconds < 0 {
            return Err(ScheduleTimeError::NegativeDuration { ticks: seconds });
        }
        Ok(Self(seconds))
    }

    /// Constructs a validated non-negative duration from exact minutes.
    pub fn from_minutes(minutes: i64) -> Result<Self, ScheduleTimeError> {
        if minutes < 0 {
            return Err(ScheduleTimeError::NegativeDuration { ticks: minutes });
        }
        let ticks = minutes
            .checked_mul(SECONDS_PER_MINUTE)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)?;
        Ok(Self(ticks))
    }

    /// Constructs a validated non-negative duration from exact hours.
    pub fn from_hours(hours: i64) -> Result<Self, ScheduleTimeError> {
        if hours < 0 {
            return Err(ScheduleTimeError::NegativeDuration { ticks: hours });
        }
        let ticks = hours
            .checked_mul(SECONDS_PER_HOUR)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)?;
        Ok(Self(ticks))
    }

    /// Constructs a validated duration from exact 24-hour calendar days.
    pub fn from_calendar_days_24h(days: i64) -> Result<Self, ScheduleTimeError> {
        if days < 0 {
            return Err(ScheduleTimeError::NegativeDuration { ticks: days });
        }
        let ticks = days
            .checked_mul(SECONDS_PER_CALENDAR_DAY)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)?;
        Ok(Self(ticks))
    }

    /// Constructs a duration using an explicit external [`DurationUnit`].
    pub fn from_unit(value: i64, unit: DurationUnit) -> Result<Self, ScheduleTimeError> {
        if value < 0 {
            return Err(ScheduleTimeError::NegativeDuration { ticks: value });
        }
        let ticks = match unit {
            DurationUnit::Seconds => value,
            DurationUnit::Minutes => value
                .checked_mul(SECONDS_PER_MINUTE)
                .ok_or(ScheduleTimeError::ArithmeticOverflow)?,
            DurationUnit::Hours => value
                .checked_mul(SECONDS_PER_HOUR)
                .ok_or(ScheduleTimeError::ArithmeticOverflow)?,
            DurationUnit::CalendarDays24h => value
                .checked_mul(SECONDS_PER_CALENDAR_DAY)
                .ok_or(ScheduleTimeError::ArithmeticOverflow)?,
            DurationUnit::ExplicitWorkdays {
                minutes_per_workday,
            } => {
                if minutes_per_workday == 0 || minutes_per_workday > 1_440 {
                    return Err(ScheduleTimeError::InvalidWorkdayDefinition {
                        minutes_per_workday,
                    });
                }
                let sec_per_day = i64::from(minutes_per_workday) * SECONDS_PER_MINUTE;
                value
                    .checked_mul(sec_per_day)
                    .ok_or(ScheduleTimeError::ArithmeticOverflow)?
            }
        };
        Ok(Self(ticks))
    }

    /// Returns the raw integer tick count (`1 tick = 1 second`).
    pub const fn ticks(self) -> i64 {
        self.0
    }

    /// Returns `true` if the duration is zero.
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// Validates that the duration is non-negative.
    pub fn validate(self) -> Result<(), ScheduleTimeError> {
        if self.0 < 0 {
            return Err(ScheduleTimeError::NegativeDuration { ticks: self.0 });
        }
        Ok(())
    }

    /// Converts to a signed duration without loss.
    pub const fn to_signed(self) -> SignedDuration {
        SignedDuration(self.0)
    }

    /// Checked addition of two durations.
    pub fn checked_add(self, rhs: Self) -> Result<Self, ScheduleTimeError> {
        self.validate()?;
        rhs.validate()?;
        self.0
            .checked_add(rhs.0)
            .map(Self)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)
    }

    /// Checked subtraction yielding a non-negative duration or error.
    pub fn checked_sub(self, rhs: Self) -> Result<Self, ScheduleTimeError> {
        self.validate()?;
        rhs.validate()?;
        let diff = self
            .0
            .checked_sub(rhs.0)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)?;
        Self::from_seconds(diff)
    }
}

/// Signed canonical duration in integer seconds (`1 tick = 1 second`).
///
/// Used for relationship lag (positive), lead (negative), zero lag, and float values.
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
#[serde(transparent)]
pub struct SignedDuration(i64);

impl SignedDuration {
    /// Zero signed duration (`0` seconds).
    pub const ZERO: Self = Self(0);

    /// Creates a signed duration from integer seconds.
    pub const fn from_seconds(seconds: i64) -> Self {
        Self(seconds)
    }

    /// Creates a signed duration from integer minutes with overflow checking.
    pub fn from_minutes(minutes: i64) -> Result<Self, ScheduleTimeError> {
        minutes
            .checked_mul(SECONDS_PER_MINUTE)
            .map(Self)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)
    }

    /// Creates a signed duration from integer hours with overflow checking.
    pub fn from_hours(hours: i64) -> Result<Self, ScheduleTimeError> {
        hours
            .checked_mul(SECONDS_PER_HOUR)
            .map(Self)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)
    }

    /// Creates a signed duration from an explicit external [`DurationUnit`].
    pub fn from_unit(value: i64, unit: DurationUnit) -> Result<Self, ScheduleTimeError> {
        let ticks = match unit {
            DurationUnit::Seconds => value,
            DurationUnit::Minutes => value
                .checked_mul(SECONDS_PER_MINUTE)
                .ok_or(ScheduleTimeError::ArithmeticOverflow)?,
            DurationUnit::Hours => value
                .checked_mul(SECONDS_PER_HOUR)
                .ok_or(ScheduleTimeError::ArithmeticOverflow)?,
            DurationUnit::CalendarDays24h => value
                .checked_mul(SECONDS_PER_CALENDAR_DAY)
                .ok_or(ScheduleTimeError::ArithmeticOverflow)?,
            DurationUnit::ExplicitWorkdays {
                minutes_per_workday,
            } => {
                if minutes_per_workday == 0 || minutes_per_workday > 1_440 {
                    return Err(ScheduleTimeError::InvalidWorkdayDefinition {
                        minutes_per_workday,
                    });
                }
                let sec_per_day = i64::from(minutes_per_workday) * SECONDS_PER_MINUTE;
                value
                    .checked_mul(sec_per_day)
                    .ok_or(ScheduleTimeError::ArithmeticOverflow)?
            }
        };
        Ok(Self(ticks))
    }

    /// Returns the raw signed tick count (`1 tick = 1 second`).
    pub const fn ticks(self) -> i64 {
        self.0
    }

    /// Returns `true` if strictly negative (lead or negative float).
    pub const fn is_negative(self) -> bool {
        self.0 < 0
    }

    /// Returns `true` if strictly positive.
    pub const fn is_positive(self) -> bool {
        self.0 > 0
    }

    /// Returns `true` if zero.
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// Checked addition.
    pub fn checked_add(self, rhs: Self) -> Result<Self, ScheduleTimeError> {
        self.0
            .checked_add(rhs.0)
            .map(Self)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)
    }

    /// Checked subtraction.
    pub fn checked_sub(self, rhs: Self) -> Result<Self, ScheduleTimeError> {
        self.0
            .checked_sub(rhs.0)
            .map(Self)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)
    }

    /// Checked negation.
    pub fn checked_neg(self) -> Result<Self, ScheduleTimeError> {
        self.0
            .checked_neg()
            .map(Self)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)
    }

    /// Converts to a non-negative [`ScheduleDuration`] if `>= 0`.
    pub fn try_to_non_negative(self) -> Result<ScheduleDuration, ScheduleTimeError> {
        ScheduleDuration::from_seconds(self.0)
    }
}

/// Canonical integer point-in-time used in CPM calculation results (`1 tick = 1 second`).
///
/// Represents an exact integer offset in seconds relative to a clearly identified
/// schedule epoch (typically `project_start` or Unix epoch, documented in
/// calculation metadata).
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
#[serde(transparent)]
pub struct ScheduleTickInstant(i64);

impl ScheduleTickInstant {
    /// Creates an instant from integer second ticks.
    pub const fn from_ticks(ticks: i64) -> Self {
        Self(ticks)
    }

    /// Returns the integer second tick value.
    pub const fn ticks(self) -> i64 {
        self.0
    }

    /// Checked addition of a signed duration offset.
    pub fn checked_add_duration(self, delta: SignedDuration) -> Result<Self, ScheduleTimeError> {
        self.0
            .checked_add(delta.ticks())
            .map(Self)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)
    }

    /// Checked signed difference (`self - other`).
    pub fn checked_diff(self, other: Self) -> Result<SignedDuration, ScheduleTimeError> {
        self.0
            .checked_sub(other.0)
            .map(SignedDuration::from_seconds)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)
    }
}

/// Time-of-day within a calendar day (`00:00:00` through `24:00:00` inclusive for end-of-day).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
    #[serde(default)]
    pub second: u8,
}

impl TimeOfDay {
    /// Midnight start of day (`00:00:00`).
    pub const MIDNIGHT_START: Self = Self {
        hour: 0,
        minute: 0,
        second: 0,
    };

    /// End of day (`24:00:00`, i.e., `86,400` seconds).
    pub const END_OF_DAY: Self = Self {
        hour: 24,
        minute: 0,
        second: 0,
    };

    /// Constructs a validated time-of-day (`00:00:00`..=`24:00:00`).
    pub fn new(hour: u8, minute: u8, second: u8) -> Result<Self, ScheduleTimeError> {
        let candidate = Self {
            hour,
            minute,
            second,
        };
        candidate.validate()?;
        Ok(candidate)
    }

    /// Convenience constructor with `second = 0`.
    pub fn hm(hour: u8, minute: u8) -> Result<Self, ScheduleTimeError> {
        Self::new(hour, minute, 0)
    }

    /// Validates that `hour`/`minute`/`second` are within `00:00:00`..=`24:00:00`.
    pub fn validate(self) -> Result<(), ScheduleTimeError> {
        let valid = if self.hour == 24 {
            self.minute == 0 && self.second == 0
        } else {
            self.hour < 24 && self.minute < 60 && self.second < 60
        };
        if !valid {
            return Err(ScheduleTimeError::InvalidTimeOfDay {
                hour: self.hour,
                minute: self.minute,
                second: self.second,
            });
        }
        Ok(())
    }

    /// Converts to seconds from `00:00:00` (`0..=86400`).
    pub fn to_seconds_of_day(self) -> Result<u32, ScheduleTimeError> {
        self.validate()?;
        Ok(u32::from(self.hour) * 3_600 + u32::from(self.minute) * 60 + u32::from(self.second))
    }
}

impl fmt::Display for TimeOfDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }
}

/// Validated time-zone identifier (IANA name such as `"Europe/Istanbul"`, `"UTC"`, or explicit offset).
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct TimeZoneId(String);

impl TimeZoneId {
    /// Coordinated Universal Time (`"UTC"`).
    pub fn utc() -> Self {
        Self("UTC".to_string())
    }

    /// Constructs a validated time-zone identifier.
    pub fn new(raw: impl Into<String>) -> Result<Self, ScheduleTimeError> {
        let s = raw.into();
        let candidate = Self(s);
        candidate.validate()?;
        Ok(candidate)
    }

    /// Returns the underlying string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Validates time-zone string format (non-empty, trimmed, no whitespace/control chars).
    pub fn validate(&self) -> Result<(), ScheduleTimeError> {
        let s = &self.0;
        if s.trim().is_empty()
            || s != s.trim()
            || s.chars().any(|c| c.is_control() || c.is_whitespace())
            || s.len() > 64
        {
            return Err(ScheduleTimeError::InvalidTimeZone(s.clone()));
        }
        Ok(())
    }
}

impl fmt::Display for TimeZoneId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Calendar date without time-of-day or time-zone (`YYYY-MM-DD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CalendarDate(pub NaiveDate);

impl CalendarDate {
    /// Constructs a calendar date from year, month (`1..=12`), and day (`1..=31`).
    pub fn from_ymd(year: i32, month: u32, day: u32) -> Option<Self> {
        NaiveDate::from_ymd_opt(year, month, day).map(Self)
    }
}

impl JsonSchema for CalendarDate {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "CalendarDate".into()
    }

    fn json_schema(_gen: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "format": "date",
            "description": "ISO-8601 calendar date (YYYY-MM-DD)"
        })
    }
}

impl fmt::Display for CalendarDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.format("%Y-%m-%d"))
    }
}

/// Local calendar date-time without an embedded UTC offset (`YYYY-MM-DDTHH:MM:SS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LocalCalendarDateTime(pub NaiveDateTime);

impl LocalCalendarDateTime {
    /// Constructs a local calendar date-time.
    pub fn from_ymd_hms(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> Option<Self> {
        NaiveDate::from_ymd_opt(year, month, day)
            .and_then(|d| d.and_hms_opt(hour, minute, second))
            .map(Self)
    }
}

impl JsonSchema for LocalCalendarDateTime {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "LocalCalendarDateTime".into()
    }

    fn json_schema(_gen: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}$",
            "description": "Local calendar date-time without UTC offset (YYYY-MM-DDTHH:MM:SS)"
        })
    }
}

impl fmt::Display for LocalCalendarDateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.format("%Y-%m-%dT%H:%M:%S"))
    }
}

/// Absolute UTC timestamp (`YYYY-MM-DDTHH:MM:SSZ`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TimestampUtc(pub DateTime<Utc>);

impl TimestampUtc {
    /// Constructs a UTC timestamp from calendar components.
    pub fn from_ymd_hms(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> Option<Self> {
        NaiveDate::from_ymd_opt(year, month, day)
            .and_then(|d| d.and_hms_opt(hour, minute, second))
            .map(|ndt| Self(DateTime::from_naive_utc_and_offset(ndt, Utc)))
    }
}

impl JsonSchema for TimestampUtc {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "TimestampUtc".into()
    }

    fn json_schema(_gen: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "format": "date-time",
            "description": "RFC-3339 absolute UTC timestamp"
        })
    }
}

impl fmt::Display for TimestampUtc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.to_rfc3339())
    }
}

/// Explicit schedule date/time representation preserving precision without silent coercion.
///
/// Date-only inputs, local calendar times, and absolute UTC timestamps are kept
/// distinct rather than silently inventing midnight times or assuming time zones.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ScheduleDateTime {
    /// Date-only specification without time-of-day or time-zone.
    DateOnly(CalendarDate),
    /// Local calendar date-time optionally tagged with an explicit time zone.
    LocalDateTime {
        date_time: LocalCalendarDateTime,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time_zone: Option<TimeZoneId>,
    },
    /// Absolute UTC instant.
    Utc(TimestampUtc),
}

impl ScheduleDateTime {
    /// Convenience constructor for [`ScheduleDateTime::DateOnly`].
    pub fn date(year: i32, month: u32, day: u32) -> Option<Self> {
        CalendarDate::from_ymd(year, month, day).map(Self::DateOnly)
    }

    /// Convenience constructor for [`ScheduleDateTime::LocalDateTime`].
    pub fn local(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
        time_zone: Option<TimeZoneId>,
    ) -> Option<Self> {
        LocalCalendarDateTime::from_ymd_hms(year, month, day, hour, minute, second).map(
            |date_time| Self::LocalDateTime {
                date_time,
                time_zone,
            },
        )
    }

    /// Convenience constructor for [`ScheduleDateTime::Utc`].
    pub fn utc(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> Option<Self> {
        TimestampUtc::from_ymd_hms(year, month, day, hour, minute, second).map(Self::Utc)
    }

    /// Validates any embedded time-zone metadata.
    pub fn validate(&self) -> Result<(), ScheduleTimeError> {
        if let Self::LocalDateTime {
            time_zone: Some(tz),
            ..
        } = self
        {
            tz.validate()?;
        }
        Ok(())
    }

    /// Compares two [`ScheduleDateTime`] values only when their representations
    /// are directly comparable without implicit time-zone or midnight assumptions.
    pub fn try_compare(&self, other: &Self) -> Result<Ordering, ScheduleTimeError> {
        match (self, other) {
            (Self::DateOnly(a), Self::DateOnly(b)) => Ok(a.cmp(b)),
            (Self::Utc(a), Self::Utc(b)) => Ok(a.cmp(b)),
            (
                Self::LocalDateTime {
                    date_time: a,
                    time_zone: tz_a,
                },
                Self::LocalDateTime {
                    date_time: b,
                    time_zone: tz_b,
                },
            ) if tz_a == tz_b => Ok(a.cmp(b)),
            _ => Err(ScheduleTimeError::IncompatibleDateTimeComparison),
        }
    }
}
