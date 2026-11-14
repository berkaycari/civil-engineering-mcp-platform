//! Deterministic calendar engine and timezone-aware working-time arithmetic.
//!
//! Converts canonical [`Calendar`] definitions into an efficient, cached,
//! timezone-aware representation operating in exact integer-second epoch ticks
//! ([`ScheduleTickInstant`]).
//!
//! ## Core Conventions
//!
//! - **Epoch:** [`ScheduleTickInstant`] ticks are signed integer Unix epoch
//!   seconds (`DateTime<Utc>::timestamp()`), making instants directly
//!   comparable across activities that use different [`TimeZoneId`]s.
//! - **Intervals:** Each intra-day working span is treated as half-open
//!   `[start, end)` in continuous seconds:
//!   - A startable working instant `t` satisfies `start <= t < end`.
//!   - A finish boundary `t` satisfies `start < t <= end`.
//! - **Calendar Resolution Precedence:** For any calendar date `D`:
//!   1. Matching [`CalendarException`] (failing closed if overlapping exceptions conflict).
//!   2. Matching [`HolidayDefinition`] (exact date or recurring annual month/day).
//!   3. Default weekday schedule in `default_working_week`.

use crate::activity::Activity;
use crate::calendar::{Calendar, CalendarExceptionKind, DaySchedule, Weekday, WorkingInterval};
use crate::dependency::LagCalendarBasis;
use crate::ids::{ActivityId, CalendarId, ProjectId};
use crate::project::Project;
use crate::schema::ScheduleModel;
use crate::time::{
    LocalCalendarDateTime, ScheduleDateTime, ScheduleDuration, ScheduleTickInstant,
    ScheduleTimeError, SignedDuration, TimeOfDay, TimeZoneId,
};
use chrono::{
    DateTime, Datelike, Duration as ChronoDuration, FixedOffset, LocalResult, NaiveDate,
    NaiveDateTime, TimeZone, Utc,
};
use chrono_tz::Tz;
use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::Mutex;
use thiserror::Error;

/// Maximum calendar search window in days before failing with [`CalendarEngineError::HorizonExceeded`].
pub const MAX_CALENDAR_SEARCH_DAYS: i64 = 36_600;

/// Role of a [`ScheduleDateTime`] when resolving [`ScheduleDateTime::DateOnly`] values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateResolutionRole {
    /// Lower bound of an activity or project start (`project_start`, `StartOnOrAfter`).
    /// Resolves to first working interval start on a working date, else `00:00:00` local time.
    StartBoundary,
    /// Strict exact start date (`StartOn`, `MandatoryStart`). Requires the date to be working.
    StrictStartDate,
    /// Upper bound for an activity start (`StartOnOrBefore`).
    /// Resolves to last working interval end on a working date, else `(D + 1) 00:00:00` local time.
    StartUpperBound,
    /// Project or constraint finish boundary (`planned_project_finish`, `FinishOnOrAfter`, `FinishOnOrBefore`).
    /// Resolves to last working interval end on a working date, else `(D + 1) 00:00:00` local time.
    FinishBoundary,
    /// Strict exact finish date (`FinishOn`, `MandatoryFinish`). Requires the date to be working.
    StrictFinishDate,
}

/// Errors produced by calendar compilation, resolution, or working-time arithmetic.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum CalendarEngineError {
    #[error("Activity '{activity_id}' has no calendar_id and project has no default_calendar_id")]
    MissingActivityCalendar { activity_id: ActivityId },
    #[error("Project has no default_calendar_id for project-default lag basis")]
    MissingProjectDefaultCalendar,
    #[error("Referenced calendar '{calendar_id}' was not found")]
    CalendarNotFound { calendar_id: CalendarId },
    #[error(
        "Calendar '{calendar_id}' belongs to project '{calendar_project_id}', expected '{expected_project_id}'"
    )]
    CalendarProjectMismatch {
        calendar_id: CalendarId,
        calendar_project_id: ProjectId,
        expected_project_id: ProjectId,
    },
    #[error("Unsupported or unknown time-zone identifier: '{time_zone}'")]
    UnsupportedTimeZone { time_zone: String },
    #[error("No explicit time zone available while resolving {context}")]
    MissingTimeZone { context: String },
    #[error("Local date-time '{local}' is ambiguous in time zone '{time_zone}' (DST fallback)")]
    AmbiguousLocalTime {
        local: LocalCalendarDateTime,
        time_zone: TimeZoneId,
    },
    #[error("Local date-time '{local}' does not exist in time zone '{time_zone}' (DST gap)")]
    NonexistentLocalTime {
        local: LocalCalendarDateTime,
        time_zone: TimeZoneId,
    },
    #[error("Invalid working interval definition: {reason}")]
    InvalidWorkingInterval { reason: String },
    #[error("Conflicting overlapping calendar exceptions in calendar '{calendar_id}' on {date}")]
    ConflictingCalendarExceptions {
        calendar_id: CalendarId,
        date: NaiveDate,
    },
    #[error("Date-only {context} resolves to non-working date {date} in calendar '{calendar_id}'")]
    ConstraintOnNonWorkingDate {
        calendar_id: CalendarId,
        date: NaiveDate,
        context: String,
    },
    #[error("Calendar '{calendar_id}' has no working time available")]
    NoWorkingTimeAvailable { calendar_id: CalendarId },
    #[error(
        "Calendar '{calendar_id}' exceeded maximum working-time search horizon of {max_days} days"
    )]
    HorizonExceeded {
        calendar_id: CalendarId,
        max_days: i64,
    },
    #[error("Calendar schedule date out of representable chrono NaiveDate range")]
    DateOutOfRange,
    #[error(transparent)]
    TimeError(#[from] ScheduleTimeError),
}

/// Compiled time zone supporting both embedded IANA time zones (with DST rules)
/// and explicit fixed UTC offsets (`+HH:MM`, `-HH:MM`, `UTC+HH:MM`, `Z`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompiledTimeZone {
    Iana(Tz),
    Fixed(FixedOffset),
}

impl CompiledTimeZone {
    /// Compiles a [`TimeZoneId`] into a deterministic timezone resolver.
    pub fn parse(tz_id: &TimeZoneId) -> Result<Self, CalendarEngineError> {
        tz_id.validate()?;
        let raw = tz_id.as_str();
        if raw == "Z" {
            return Ok(Self::Iana(Tz::UTC));
        }
        if let Ok(tz) = Tz::from_str(raw) {
            return Ok(Self::Iana(tz));
        }
        if let Some(offset) = parse_fixed_offset(raw) {
            return Ok(Self::Fixed(offset));
        }
        Err(CalendarEngineError::UnsupportedTimeZone {
            time_zone: raw.to_string(),
        })
    }

    /// Resolves a naive local date-time to an unambiguous Unix epoch instant.
    pub fn resolve_local(
        &self,
        local: NaiveDateTime,
        tz_id: &TimeZoneId,
    ) -> Result<ScheduleTickInstant, CalendarEngineError> {
        let local_res = match self {
            Self::Iana(tz) => tz.from_local_datetime(&local).map(|dt| dt.timestamp()),
            Self::Fixed(offset) => offset.from_local_datetime(&local).map(|dt| dt.timestamp()),
        };
        match local_res {
            LocalResult::Single(ts) => Ok(ScheduleTickInstant::from_ticks(ts)),
            LocalResult::Ambiguous(_, _) => Err(CalendarEngineError::AmbiguousLocalTime {
                local: LocalCalendarDateTime(local),
                time_zone: tz_id.clone(),
            }),
            LocalResult::None => Err(CalendarEngineError::NonexistentLocalTime {
                local: LocalCalendarDateTime(local),
                time_zone: tz_id.clone(),
            }),
        }
    }

    /// Returns the local calendar date corresponding to an absolute UTC instant.
    pub fn local_date_of(
        &self,
        instant: ScheduleTickInstant,
    ) -> Result<NaiveDate, CalendarEngineError> {
        let utc = DateTime::<Utc>::from_timestamp(instant.ticks(), 0)
            .ok_or(CalendarEngineError::DateOutOfRange)?;
        Ok(match self {
            Self::Iana(tz) => utc.with_timezone(tz).date_naive(),
            Self::Fixed(offset) => utc.with_timezone(offset).date_naive(),
        })
    }
}

fn parse_fixed_offset(raw: &str) -> Option<FixedOffset> {
    let trimmed = raw.strip_prefix("UTC").unwrap_or(raw);
    let bytes = trimmed.as_bytes();
    if bytes.len() != 6 || (bytes[0] != b'+' && bytes[0] != b'-') || bytes[3] != b':' {
        return None;
    }
    let sign = if bytes[0] == b'-' { -1 } else { 1 };
    let hours: i32 = std::str::from_utf8(&bytes[1..3]).ok()?.parse().ok()?;
    let minutes: i32 = std::str::from_utf8(&bytes[4..6]).ok()?.parse().ok()?;
    if hours > 23 || minutes >= 60 {
        return None;
    }
    let total_secs = sign * (hours * 3_600 + minutes * 60);
    FixedOffset::east_opt(total_secs)
}

/// Resolves a calendar-independent [`ScheduleDateTime`] using explicit timezone precedence.
pub fn resolve_project_datetime(
    dt: &ScheduleDateTime,
    calendar: Option<&CompiledCalendar>,
    project_tz: Option<&TimeZoneId>,
    role: DateResolutionRole,
    context: &str,
) -> Result<ScheduleTickInstant, CalendarEngineError> {
    if let Some(cal) = calendar {
        return cal.resolve_schedule_date_time(dt, role, context);
    }
    match dt {
        ScheduleDateTime::Utc(ts) => Ok(ScheduleTickInstant::from_ticks(ts.0.timestamp())),
        ScheduleDateTime::LocalDateTime {
            date_time,
            time_zone,
        } => {
            let tz_id = time_zone.as_ref().or(project_tz).ok_or_else(|| {
                CalendarEngineError::MissingTimeZone {
                    context: context.to_string(),
                }
            })?;
            let tz = CompiledTimeZone::parse(tz_id)?;
            tz.resolve_local(date_time.0, tz_id)
        }
        ScheduleDateTime::DateOnly(_) => Err(CalendarEngineError::MissingTimeZone {
            context: context.to_string(),
        }),
    }
}

/// Compiled working calendar with memoized per-day epoch intervals `[start, end)`.
pub struct CompiledCalendar {
    calendar: Calendar,
    time_zone: CompiledTimeZone,
    day_cache: Mutex<BTreeMap<NaiveDate, Vec<(i64, i64)>>>,
    has_default_working_day: bool,
    latest_working_exception_date: Option<NaiveDate>,
    earliest_working_exception_date: Option<NaiveDate>,
}

impl std::fmt::Debug for CompiledCalendar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompiledCalendar")
            .field("calendar_id", &self.calendar.calendar_id)
            .field("time_zone", &self.calendar.time_zone)
            .finish()
    }
}

impl CompiledCalendar {
    /// Compiles and validates a canonical [`Calendar`].
    pub fn compile(calendar: Calendar) -> Result<Self, CalendarEngineError> {
        let time_zone = CompiledTimeZone::parse(&calendar.time_zone)?;

        for day in Weekday::ALL {
            let Some(sched) = calendar.default_working_week.days.get(&day) else {
                return Err(CalendarEngineError::InvalidWorkingInterval {
                    reason: format!(
                        "Calendar '{}' is missing weekday {:?} in default_working_week",
                        calendar.calendar_id, day
                    ),
                });
            };
            validate_day_schedule(&calendar.calendar_id, sched)?;
        }

        let mut latest_working_exception_date: Option<NaiveDate> = None;
        let mut earliest_working_exception_date: Option<NaiveDate> = None;
        for exc in &calendar.exceptions {
            if exc.start_date > exc.end_date {
                return Err(CalendarEngineError::InvalidWorkingInterval {
                    reason: format!(
                        "Calendar '{}' exception range {}..{} is inverted",
                        calendar.calendar_id, exc.start_date, exc.end_date
                    ),
                });
            }
            match exc.kind {
                CalendarExceptionKind::Working => {
                    validate_sorted_intervals(&calendar.calendar_id, &exc.intervals)?;
                    if exc.intervals.is_empty() {
                        return Err(CalendarEngineError::InvalidWorkingInterval {
                            reason: format!(
                                "Calendar '{}' working exception {}..{} has no intervals",
                                calendar.calendar_id, exc.start_date, exc.end_date
                            ),
                        });
                    }
                    latest_working_exception_date = Some(
                        latest_working_exception_date
                            .map_or(exc.end_date.0, |d| d.max(exc.end_date.0)),
                    );
                    earliest_working_exception_date = Some(
                        earliest_working_exception_date
                            .map_or(exc.start_date.0, |d| d.min(exc.start_date.0)),
                    );
                }
                CalendarExceptionKind::NonWorking => {
                    if !exc.intervals.is_empty() {
                        return Err(CalendarEngineError::InvalidWorkingInterval {
                            reason: format!(
                                "Calendar '{}' non-working exception {}..{} defines intervals",
                                calendar.calendar_id, exc.start_date, exc.end_date
                            ),
                        });
                    }
                }
            }
        }

        let has_default_working_day = calendar
            .default_working_week
            .days
            .values()
            .any(|d| d.is_working && !d.intervals.is_empty());

        Ok(Self {
            calendar,
            time_zone,
            day_cache: Mutex::new(BTreeMap::new()),
            has_default_working_day,
            latest_working_exception_date,
            earliest_working_exception_date,
        })
    }

    /// Returns the underlying canonical [`Calendar`].
    pub fn calendar(&self) -> &Calendar {
        &self.calendar
    }

    /// Returns the compiled timezone resolver.
    pub fn time_zone(&self) -> &CompiledTimeZone {
        &self.time_zone
    }

    /// Returns the resolved half-open UTC epoch intervals `[start, end)` for `date`.
    pub fn day_intervals(&self, date: NaiveDate) -> Result<Vec<(i64, i64)>, CalendarEngineError> {
        let mut cache = self.lock_cache();
        Ok(self.get_or_compute_day(date, &mut cache)?.clone())
    }

    /// Returns `true` if `date` has at least one non-empty working interval.
    pub fn is_working_date(&self, date: NaiveDate) -> Result<bool, CalendarEngineError> {
        let mut cache = self.lock_cache();
        Ok(!self.get_or_compute_day(date, &mut cache)?.is_empty())
    }

    /// Returns `true` when `instant` lies inside a half-open working interval `[s, e)`.
    pub fn is_working_instant(
        &self,
        instant: ScheduleTickInstant,
    ) -> Result<bool, CalendarEngineError> {
        let date = self.time_zone.local_date_of(instant)?;
        let mut cache = self.lock_cache();
        for check_date in neighboring_dates(date)? {
            let intervals = self.get_or_compute_day(check_date, &mut cache)?;
            if intervals
                .iter()
                .any(|&(s, e)| instant.ticks() >= s && instant.ticks() < e)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Returns `true` when `instant` is a valid finish boundary inside `(s, e]`.
    pub fn is_working_finish_instant(
        &self,
        instant: ScheduleTickInstant,
    ) -> Result<bool, CalendarEngineError> {
        let t = instant.ticks();
        let probe_date = self.time_zone.local_date_of(instant)?;
        let mut cache = self.lock_cache();
        for check_date in neighboring_dates(probe_date)? {
            let intervals = self.get_or_compute_day(check_date, &mut cache)?;
            if intervals.iter().any(|&(s, e)| t > s && t <= e) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Returns the smallest working start-able instant `t' >= instant` where `s <= t' < e`.
    pub fn next_working_instant(
        &self,
        instant: ScheduleTickInstant,
    ) -> Result<ScheduleTickInstant, CalendarEngineError> {
        let start_date = self.time_zone.local_date_of(instant)?;
        let mut cache = self.lock_cache();
        let start_day = prev_naive_date(start_date)?;
        let t = instant.ticks();

        for offset in 0..=MAX_CALENDAR_SEARCH_DAYS {
            let cur_date = add_naive_days(start_day, offset)?;
            if !self.has_potential_working_forward(cur_date) {
                return Err(CalendarEngineError::NoWorkingTimeAvailable {
                    calendar_id: self.calendar.calendar_id.clone(),
                });
            }
            let intervals = self.get_or_compute_day(cur_date, &mut cache)?;
            for &(s, e) in intervals {
                if t < s {
                    return Ok(ScheduleTickInstant::from_ticks(s));
                }
                if t >= s && t < e {
                    return Ok(instant);
                }
            }
        }

        Err(CalendarEngineError::HorizonExceeded {
            calendar_id: self.calendar.calendar_id.clone(),
            max_days: MAX_CALENDAR_SEARCH_DAYS,
        })
    }

    /// Returns the largest working instant `t' <= instant` belonging to `[s, e)`.
    pub fn previous_working_instant(
        &self,
        instant: ScheduleTickInstant,
    ) -> Result<ScheduleTickInstant, CalendarEngineError> {
        let start_date = self.time_zone.local_date_of(instant)?;
        let mut cache = self.lock_cache();
        let first_day = next_naive_date(start_date)?;
        let t = instant.ticks();

        for offset in 0..=MAX_CALENDAR_SEARCH_DAYS {
            let cur_date = sub_naive_days(first_day, offset)?;
            if !self.has_potential_working_backward(cur_date) {
                return Err(CalendarEngineError::NoWorkingTimeAvailable {
                    calendar_id: self.calendar.calendar_id.clone(),
                });
            }
            let intervals = self.get_or_compute_day(cur_date, &mut cache)?;
            for &(s, e) in intervals.iter().rev() {
                if t >= e {
                    return Ok(ScheduleTickInstant::from_ticks(e - 1));
                }
                if t >= s && t < e {
                    return Ok(instant);
                }
            }
        }

        Err(CalendarEngineError::HorizonExceeded {
            calendar_id: self.calendar.calendar_id.clone(),
            max_days: MAX_CALENDAR_SEARCH_DAYS,
        })
    }

    /// Returns the largest valid finish boundary `t' <= instant` belonging to `(s, e]`.
    pub fn previous_working_finish_instant(
        &self,
        instant: ScheduleTickInstant,
    ) -> Result<ScheduleTickInstant, CalendarEngineError> {
        let start_date = self.time_zone.local_date_of(instant)?;
        let mut cache = self.lock_cache();
        let first_day = next_naive_date(start_date)?;
        let t = instant.ticks();

        for offset in 0..=MAX_CALENDAR_SEARCH_DAYS {
            let cur_date = sub_naive_days(first_day, offset)?;
            if !self.has_potential_working_backward(cur_date) {
                return Err(CalendarEngineError::NoWorkingTimeAvailable {
                    calendar_id: self.calendar.calendar_id.clone(),
                });
            }
            let intervals = self.get_or_compute_day(cur_date, &mut cache)?;
            for &(s, e) in intervals.iter().rev() {
                if t >= e {
                    return Ok(ScheduleTickInstant::from_ticks(e));
                }
                if t > s && t <= e {
                    return Ok(instant);
                }
            }
        }

        Err(CalendarEngineError::HorizonExceeded {
            calendar_id: self.calendar.calendar_id.clone(),
            max_days: MAX_CALENDAR_SEARCH_DAYS,
        })
    }

    /// Adds a non-negative working duration starting at `start`.
    ///
    /// For `duration == 0`, returns `start` directly so milestones do not jump
    /// across non-working gaps. For `duration > 0`, aligns to the next working
    /// instant `[s, e)` if needed and advances interval-by-interval, returning
    /// the finish instant on `(s, e]`.
    pub fn add_working_duration(
        &self,
        start: ScheduleTickInstant,
        duration: ScheduleDuration,
    ) -> Result<ScheduleTickInstant, CalendarEngineError> {
        duration.validate()?;
        let mut remaining = duration.ticks();
        if remaining == 0 {
            return Ok(start);
        }

        let start_date = self.time_zone.local_date_of(start)?;
        let first_day = prev_naive_date(start_date)?;
        let mut cache = self.lock_cache();
        let mut cursor = start.ticks();
        let mut scanned_days = 0_i64;
        let mut cur_date = first_day;

        while scanned_days <= MAX_CALENDAR_SEARCH_DAYS {
            if !self.has_potential_working_forward(cur_date) {
                return Err(CalendarEngineError::NoWorkingTimeAvailable {
                    calendar_id: self.calendar.calendar_id.clone(),
                });
            }
            let intervals = self.get_or_compute_day(cur_date, &mut cache)?;
            for &(s, e) in intervals {
                if e <= cursor {
                    continue;
                }
                let effective_start = cursor.max(s);
                let avail = e - effective_start;
                if remaining <= avail {
                    return Ok(ScheduleTickInstant::from_ticks(effective_start + remaining));
                }
                remaining -= avail;
                cursor = e;
            }
            cur_date = next_naive_date(cur_date)?;
            scanned_days += 1;
        }

        Err(CalendarEngineError::HorizonExceeded {
            calendar_id: self.calendar.calendar_id.clone(),
            max_days: MAX_CALENDAR_SEARCH_DAYS,
        })
    }

    /// Subtracts a non-negative working duration backward from `finish`.
    ///
    /// Exact inverse of [`Self::add_working_duration`]: for `duration > 0`,
    /// aligns to the previous finish boundary `(s, e]` if needed and steps
    /// backward interval-by-interval, returning the start instant on `[s, e)`.
    pub fn subtract_working_duration(
        &self,
        finish: ScheduleTickInstant,
        duration: ScheduleDuration,
    ) -> Result<ScheduleTickInstant, CalendarEngineError> {
        duration.validate()?;
        let mut remaining = duration.ticks();
        if remaining == 0 {
            return Ok(finish);
        }

        let finish_date = self.time_zone.local_date_of(finish)?;
        let first_day = next_naive_date(finish_date)?;
        let mut cache = self.lock_cache();
        let mut cursor = finish.ticks();
        let mut scanned_days = 0_i64;
        let mut cur_date = first_day;

        while scanned_days <= MAX_CALENDAR_SEARCH_DAYS {
            if !self.has_potential_working_backward(cur_date) {
                return Err(CalendarEngineError::NoWorkingTimeAvailable {
                    calendar_id: self.calendar.calendar_id.clone(),
                });
            }
            let intervals = self.get_or_compute_day(cur_date, &mut cache)?;
            for &(s, e) in intervals.iter().rev() {
                if s >= cursor {
                    continue;
                }
                let effective_end = cursor.min(e);
                let avail = effective_end - s;
                if remaining <= avail {
                    return Ok(ScheduleTickInstant::from_ticks(effective_end - remaining));
                }
                remaining -= avail;
                cursor = s;
            }
            cur_date = prev_naive_date(cur_date)?;
            scanned_days += 1;
        }

        Err(CalendarEngineError::HorizonExceeded {
            calendar_id: self.calendar.calendar_id.clone(),
            max_days: MAX_CALENDAR_SEARCH_DAYS,
        })
    }

    /// Adds a signed working duration (`> 0` forward, `< 0` backward, `0` unchanged).
    pub fn add_signed_working_duration(
        &self,
        instant: ScheduleTickInstant,
        delta: SignedDuration,
    ) -> Result<ScheduleTickInstant, CalendarEngineError> {
        if delta.is_zero() {
            return Ok(instant);
        }
        if delta.is_positive() {
            let pos = ScheduleDuration::from_seconds(delta.ticks())?;
            self.add_working_duration(instant, pos)
        } else {
            let abs = delta
                .ticks()
                .checked_neg()
                .ok_or(ScheduleTimeError::ArithmeticOverflow)?;
            let pos = ScheduleDuration::from_seconds(abs)?;
            self.subtract_working_duration(instant, pos)
        }
    }

    /// Computes exact signed working seconds between `start` and `end`.
    ///
    /// Positive when `end > start`, negative when `end < start`, and `0` when equal.
    pub fn working_duration_between(
        &self,
        start: ScheduleTickInstant,
        end: ScheduleTickInstant,
    ) -> Result<SignedDuration, CalendarEngineError> {
        if start == end {
            return Ok(SignedDuration::ZERO);
        }
        let (sign, lo, hi) = if start < end {
            (1_i64, start, end)
        } else {
            (-1_i64, end, start)
        };

        let lo_date = self.time_zone.local_date_of(lo)?;
        let hi_date = self.time_zone.local_date_of(hi)?;
        let first_day = prev_naive_date(lo_date)?;
        let last_day = next_naive_date(hi_date)?;

        let span_days = (last_day - first_day).num_days();
        if span_days > MAX_CALENDAR_SEARCH_DAYS * 10 {
            return Err(CalendarEngineError::HorizonExceeded {
                calendar_id: self.calendar.calendar_id.clone(),
                max_days: MAX_CALENDAR_SEARCH_DAYS * 10,
            });
        }

        let mut cache = self.lock_cache();
        let mut cur = first_day;
        let mut total: i64 = 0;
        let lo_t = lo.ticks();
        let hi_t = hi.ticks();

        while cur <= last_day {
            let intervals = self.get_or_compute_day(cur, &mut cache)?;
            for &(s, e) in intervals {
                let overlap_start = s.max(lo_t);
                let overlap_end = e.min(hi_t);
                if overlap_end > overlap_start {
                    total = total
                        .checked_add(overlap_end - overlap_start)
                        .ok_or(ScheduleTimeError::ArithmeticOverflow)?;
                }
            }
            cur = next_naive_date(cur)?;
        }

        let signed = total
            .checked_mul(sign)
            .ok_or(ScheduleTimeError::ArithmeticOverflow)?;
        Ok(SignedDuration::from_seconds(signed))
    }

    /// Resolves a [`ScheduleDateTime`] into an unambiguous [`ScheduleTickInstant`].
    pub fn resolve_schedule_date_time(
        &self,
        dt: &ScheduleDateTime,
        role: DateResolutionRole,
        context: &str,
    ) -> Result<ScheduleTickInstant, CalendarEngineError> {
        match dt {
            ScheduleDateTime::Utc(ts) => Ok(ScheduleTickInstant::from_ticks(ts.0.timestamp())),
            ScheduleDateTime::LocalDateTime {
                date_time,
                time_zone,
            } => {
                let tz_id = time_zone.as_ref().unwrap_or(&self.calendar.time_zone);
                let tz = CompiledTimeZone::parse(tz_id)?;
                tz.resolve_local(date_time.0, tz_id)
            }
            ScheduleDateTime::DateOnly(cal_date) => {
                let date = cal_date.0;
                let intervals = self.day_intervals(date)?;
                match role {
                    DateResolutionRole::StartBoundary => {
                        if let Some(&(first_start, _)) = intervals.first() {
                            Ok(ScheduleTickInstant::from_ticks(first_start))
                        } else {
                            let midnight = date
                                .and_hms_opt(0, 0, 0)
                                .ok_or(CalendarEngineError::DateOutOfRange)?;
                            self.time_zone
                                .resolve_local(midnight, &self.calendar.time_zone)
                        }
                    }
                    DateResolutionRole::StrictStartDate => {
                        if let Some(&(first_start, _)) = intervals.first() {
                            Ok(ScheduleTickInstant::from_ticks(first_start))
                        } else {
                            Err(CalendarEngineError::ConstraintOnNonWorkingDate {
                                calendar_id: self.calendar.calendar_id.clone(),
                                date,
                                context: context.to_string(),
                            })
                        }
                    }
                    DateResolutionRole::StartUpperBound | DateResolutionRole::FinishBoundary => {
                        if let Some(&(_, last_end)) = intervals.last() {
                            Ok(ScheduleTickInstant::from_ticks(last_end))
                        } else {
                            let next_d = next_naive_date(date)?;
                            let next_midnight = next_d
                                .and_hms_opt(0, 0, 0)
                                .ok_or(CalendarEngineError::DateOutOfRange)?;
                            self.time_zone
                                .resolve_local(next_midnight, &self.calendar.time_zone)
                        }
                    }
                    DateResolutionRole::StrictFinishDate => {
                        if let Some(&(_, last_end)) = intervals.last() {
                            Ok(ScheduleTickInstant::from_ticks(last_end))
                        } else {
                            Err(CalendarEngineError::ConstraintOnNonWorkingDate {
                                calendar_id: self.calendar.calendar_id.clone(),
                                date,
                                context: context.to_string(),
                            })
                        }
                    }
                }
            }
        }
    }

    fn lock_cache(&self) -> std::sync::MutexGuard<'_, BTreeMap<NaiveDate, Vec<(i64, i64)>>> {
        self.day_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn has_potential_working_forward(&self, cur_date: NaiveDate) -> bool {
        self.has_default_working_day
            || self
                .latest_working_exception_date
                .is_some_and(|latest| cur_date <= latest)
    }

    fn has_potential_working_backward(&self, cur_date: NaiveDate) -> bool {
        self.has_default_working_day
            || self
                .earliest_working_exception_date
                .is_some_and(|earliest| cur_date >= earliest)
    }

    fn get_or_compute_day<'a>(
        &self,
        date: NaiveDate,
        cache: &'a mut BTreeMap<NaiveDate, Vec<(i64, i64)>>,
    ) -> Result<&'a Vec<(i64, i64)>, CalendarEngineError> {
        use std::collections::btree_map::Entry;
        match cache.entry(date) {
            Entry::Occupied(o) => Ok(o.into_mut()),
            Entry::Vacant(v) => {
                let computed = self.compute_day_intervals(date)?;
                Ok(v.insert(computed))
            }
        }
    }

    fn compute_day_intervals(
        &self,
        date: NaiveDate,
    ) -> Result<Vec<(i64, i64)>, CalendarEngineError> {
        // Precedence 1: CalendarException (failing closed if overlapping exceptions disagree).
        let matching_exceptions: Vec<_> = self
            .calendar
            .exceptions
            .iter()
            .filter(|e| e.start_date.0 <= date && date <= e.end_date.0)
            .collect();

        if let Some(first) = matching_exceptions.first() {
            let mut first_sorted = first.intervals.clone();
            first_sorted.sort();
            for other in matching_exceptions.iter().skip(1) {
                let mut other_sorted = other.intervals.clone();
                other_sorted.sort();
                if other.kind != first.kind || other_sorted != first_sorted {
                    return Err(CalendarEngineError::ConflictingCalendarExceptions {
                        calendar_id: self.calendar.calendar_id.clone(),
                        date,
                    });
                }
            }
            return match first.kind {
                CalendarExceptionKind::NonWorking => Ok(Vec::new()),
                CalendarExceptionKind::Working => self.resolve_day_spans(date, &first_sorted),
            };
        }

        // Precedence 2: HolidayDefinition (exact or recurring annual).
        let is_holiday = self.calendar.holidays.iter().any(|h| {
            h.date.0 == date
                || (h.is_recurring_annual
                    && h.date.0.month() == date.month()
                    && h.date.0.day() == date.day())
        });
        if is_holiday {
            return Ok(Vec::new());
        }

        // Precedence 3: Default weekly pattern.
        let weekday = chrono_weekday_to_domain(date.weekday());
        let sched = self
            .calendar
            .default_working_week
            .days
            .get(&weekday)
            .ok_or_else(|| CalendarEngineError::InvalidWorkingInterval {
                reason: format!(
                    "Calendar '{}' missing weekday {:?}",
                    self.calendar.calendar_id, weekday
                ),
            })?;
        if !sched.is_working {
            return Ok(Vec::new());
        }
        let mut sorted = sched.intervals.clone();
        sorted.sort();
        self.resolve_day_spans(date, &sorted)
    }

    fn resolve_day_spans(
        &self,
        date: NaiveDate,
        sorted_intervals: &[WorkingInterval],
    ) -> Result<Vec<(i64, i64)>, CalendarEngineError> {
        let mut out = Vec::with_capacity(sorted_intervals.len());
        for iv in sorted_intervals {
            let start_local = resolve_time_of_day_naive(date, iv.start)?;
            let end_local = resolve_time_of_day_naive(date, iv.end)?;
            let start_tick = self
                .time_zone
                .resolve_local(start_local, &self.calendar.time_zone)?
                .ticks();
            let end_tick = self
                .time_zone
                .resolve_local(end_local, &self.calendar.time_zone)?
                .ticks();
            if start_tick >= end_tick {
                return Err(CalendarEngineError::InvalidWorkingInterval {
                    reason: format!(
                        "Calendar '{}' interval {}..{} on {} does not yield positive elapsed time after timezone resolution",
                        self.calendar.calendar_id, iv.start, iv.end, date
                    ),
                });
            }
            out.push((start_tick, end_tick));
        }
        Ok(out)
    }
}

/// Registry of compiled calendars for a [`ScheduleModel`].
#[derive(Debug)]
pub struct CalendarRegistry {
    project_id: ProjectId,
    default_calendar_id: Option<CalendarId>,
    calendars: BTreeMap<CalendarId, CompiledCalendar>,
}

impl CalendarRegistry {
    /// Compiles all calendars in `model` and checks project ownership.
    pub fn from_model(model: &ScheduleModel) -> Result<Self, CalendarEngineError> {
        Self::from_parts(&model.project, &model.calendars)
    }

    /// Compiles calendars from a [`Project`] and slice of [`Calendar`]s.
    pub fn from_parts(
        project: &Project,
        calendars_slice: &[Calendar],
    ) -> Result<Self, CalendarEngineError> {
        let mut calendars = BTreeMap::new();
        for cal in calendars_slice {
            if cal.project_id != project.project_id {
                return Err(CalendarEngineError::CalendarProjectMismatch {
                    calendar_id: cal.calendar_id.clone(),
                    calendar_project_id: cal.project_id.clone(),
                    expected_project_id: project.project_id.clone(),
                });
            }
            let compiled = CompiledCalendar::compile(cal.clone())?;
            calendars.insert(cal.calendar_id.clone(), compiled);
        }

        if let Some(default_id) = &project.default_calendar_id {
            if !calendars.contains_key(default_id) {
                return Err(CalendarEngineError::CalendarNotFound {
                    calendar_id: default_id.clone(),
                });
            }
        }

        Ok(Self {
            project_id: project.project_id.clone(),
            default_calendar_id: project.default_calendar_id.clone(),
            calendars,
        })
    }

    /// Returns the project ID bound to this registry.
    pub fn project_id(&self) -> &ProjectId {
        &self.project_id
    }

    /// Returns the project's compiled default calendar, if configured.
    pub fn default_calendar(&self) -> Option<&CompiledCalendar> {
        self.default_calendar_id
            .as_ref()
            .and_then(|id| self.calendars.get(id))
    }

    /// Looks up a compiled calendar by ID.
    pub fn get(&self, id: &CalendarId) -> Result<&CompiledCalendar, CalendarEngineError> {
        self.calendars
            .get(id)
            .ok_or_else(|| CalendarEngineError::CalendarNotFound {
                calendar_id: id.clone(),
            })
    }

    /// Resolves the effective calendar for `activity` using explicit precedence:
    /// 1. `activity.calendar_id` when present.
    /// 2. `project.default_calendar_id`.
    /// 3. Fails closed with an explicit error (no silent 5d/8h fallback).
    pub fn resolve_for_activity(
        &self,
        activity: &Activity,
    ) -> Result<&CompiledCalendar, CalendarEngineError> {
        if let Some(cal_id) = &activity.calendar_id {
            return self.get(cal_id);
        }
        if let Some(default_id) = &self.default_calendar_id {
            return self.get(default_id);
        }
        Err(CalendarEngineError::MissingActivityCalendar {
            activity_id: activity.activity_id.clone(),
        })
    }

    /// Resolves which calendar (or 24-hour physical clock) governs a dependency's lag.
    pub fn resolve_lag_basis<'a>(
        &'a self,
        basis: &LagCalendarBasis,
        pred_cal: &'a CompiledCalendar,
        succ_cal: &'a CompiledCalendar,
    ) -> Result<ResolvedLagCalendar<'a>, CalendarEngineError> {
        match basis {
            LagCalendarBasis::PredecessorCalendar => Ok(ResolvedLagCalendar::Calendar(pred_cal)),
            LagCalendarBasis::SuccessorCalendar => Ok(ResolvedLagCalendar::Calendar(succ_cal)),
            LagCalendarBasis::ProjectDefaultCalendar => {
                let cal = self
                    .default_calendar()
                    .ok_or(CalendarEngineError::MissingProjectDefaultCalendar)?;
                Ok(ResolvedLagCalendar::Calendar(cal))
            }
            LagCalendarBasis::TwentyFourHourCalendar => Ok(ResolvedLagCalendar::TwentyFourHour),
            LagCalendarBasis::ExplicitCalendar(cal_id) => {
                Ok(ResolvedLagCalendar::Calendar(self.get(cal_id)?))
            }
        }
    }
}

/// Resolved calendar target for dependency lag calculations.
#[derive(Debug, Clone, Copy)]
pub enum ResolvedLagCalendar<'a> {
    Calendar(&'a CompiledCalendar),
    TwentyFourHour,
}

impl<'a> ResolvedLagCalendar<'a> {
    /// Applies forward dependency lag `t + lag` under the selected calendar basis.
    pub fn apply_lag(
        self,
        base: ScheduleTickInstant,
        lag: SignedDuration,
    ) -> Result<ScheduleTickInstant, CalendarEngineError> {
        if lag.is_zero() {
            return Ok(base);
        }
        match self {
            Self::TwentyFourHour => base
                .checked_add_duration(lag)
                .map_err(CalendarEngineError::from),
            Self::Calendar(cal) => {
                if lag.is_positive() {
                    let aligned = cal.next_working_instant(base)?;
                    cal.add_working_duration(aligned, ScheduleDuration::from_seconds(lag.ticks())?)
                } else {
                    let abs = lag
                        .ticks()
                        .checked_neg()
                        .ok_or(ScheduleTimeError::ArithmeticOverflow)?;
                    let aligned = cal.previous_working_finish_instant(base)?;
                    cal.subtract_working_duration(aligned, ScheduleDuration::from_seconds(abs)?)
                }
            }
        }
    }

    /// Applies inverse backward dependency lag `t - lag` (exact dual of [`Self::apply_lag`]).
    pub fn unapply_lag(
        self,
        target: ScheduleTickInstant,
        lag: SignedDuration,
    ) -> Result<ScheduleTickInstant, CalendarEngineError> {
        if lag.is_zero() {
            return Ok(target);
        }
        match self {
            Self::TwentyFourHour => {
                let neg = lag.checked_neg()?;
                target
                    .checked_add_duration(neg)
                    .map_err(CalendarEngineError::from)
            }
            Self::Calendar(cal) => {
                if lag.is_positive() {
                    let aligned = cal.previous_working_finish_instant(target)?;
                    cal.subtract_working_duration(
                        aligned,
                        ScheduleDuration::from_seconds(lag.ticks())?,
                    )
                } else {
                    let abs = lag
                        .ticks()
                        .checked_neg()
                        .ok_or(ScheduleTimeError::ArithmeticOverflow)?;
                    let aligned = cal.next_working_instant(target)?;
                    cal.add_working_duration(aligned, ScheduleDuration::from_seconds(abs)?)
                }
            }
        }
    }
}

fn validate_day_schedule(
    calendar_id: &CalendarId,
    sched: &DaySchedule,
) -> Result<(), CalendarEngineError> {
    if sched.is_working && sched.intervals.is_empty() {
        return Err(CalendarEngineError::InvalidWorkingInterval {
            reason: format!(
                "Calendar '{}' marks a working weekday with no intervals",
                calendar_id
            ),
        });
    }
    if !sched.is_working && !sched.intervals.is_empty() {
        return Err(CalendarEngineError::InvalidWorkingInterval {
            reason: format!(
                "Calendar '{}' marks a non-working weekday with working intervals",
                calendar_id
            ),
        });
    }
    validate_sorted_intervals(calendar_id, &sched.intervals)
}

fn validate_sorted_intervals(
    calendar_id: &CalendarId,
    intervals: &[WorkingInterval],
) -> Result<(), CalendarEngineError> {
    let mut sorted = intervals.to_vec();
    sorted.sort();
    let mut prev_end: Option<u32> = None;
    for iv in sorted {
        let s = iv.start.to_seconds_of_day()?;
        let e = iv.end.to_seconds_of_day()?;
        if s >= e {
            return Err(CalendarEngineError::InvalidWorkingInterval {
                reason: format!(
                    "Calendar '{}' interval {}..{} must have start < end",
                    calendar_id, iv.start, iv.end
                ),
            });
        }
        if let Some(pe) = prev_end {
            if s < pe {
                return Err(CalendarEngineError::InvalidWorkingInterval {
                    reason: format!(
                        "Calendar '{}' contains overlapping interval starting at {}",
                        calendar_id, iv.start
                    ),
                });
            }
        }
        prev_end = Some(e);
    }
    Ok(())
}

fn resolve_time_of_day_naive(
    date: NaiveDate,
    tod: TimeOfDay,
) -> Result<NaiveDateTime, CalendarEngineError> {
    tod.validate()?;
    if tod.hour == 24 {
        let next = next_naive_date(date)?;
        next.and_hms_opt(0, 0, 0)
            .ok_or(CalendarEngineError::DateOutOfRange)
    } else {
        date.and_hms_opt(
            u32::from(tod.hour),
            u32::from(tod.minute),
            u32::from(tod.second),
        )
        .ok_or(CalendarEngineError::DateOutOfRange)
    }
}

fn chrono_weekday_to_domain(wd: chrono::Weekday) -> Weekday {
    match wd {
        chrono::Weekday::Mon => Weekday::Monday,
        chrono::Weekday::Tue => Weekday::Tuesday,
        chrono::Weekday::Wed => Weekday::Wednesday,
        chrono::Weekday::Thu => Weekday::Thursday,
        chrono::Weekday::Fri => Weekday::Friday,
        chrono::Weekday::Sat => Weekday::Saturday,
        chrono::Weekday::Sun => Weekday::Sunday,
    }
}

fn next_naive_date(date: NaiveDate) -> Result<NaiveDate, CalendarEngineError> {
    date.checked_add_signed(ChronoDuration::days(1))
        .ok_or(CalendarEngineError::DateOutOfRange)
}

fn prev_naive_date(date: NaiveDate) -> Result<NaiveDate, CalendarEngineError> {
    date.checked_sub_signed(ChronoDuration::days(1))
        .ok_or(CalendarEngineError::DateOutOfRange)
}

fn add_naive_days(date: NaiveDate, days: i64) -> Result<NaiveDate, CalendarEngineError> {
    date.checked_add_signed(ChronoDuration::days(days))
        .ok_or(CalendarEngineError::DateOutOfRange)
}

fn sub_naive_days(date: NaiveDate, days: i64) -> Result<NaiveDate, CalendarEngineError> {
    date.checked_sub_signed(ChronoDuration::days(days))
        .ok_or(CalendarEngineError::DateOutOfRange)
}

fn neighboring_dates(date: NaiveDate) -> Result<[NaiveDate; 3], CalendarEngineError> {
    Ok([prev_naive_date(date)?, date, next_naive_date(date)?])
}
