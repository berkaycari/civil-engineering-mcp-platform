//! Comprehensive offline test suite for the M7.2 CalendarEngine.

use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarDate,
    CalendarEngineError, CalendarException, CalendarExceptionKind, CalendarId, CalendarRegistry,
    CalendarType, CompiledCalendar, CompiledTimeZone, CostAmount, CurrencyCode, DateResolutionRole,
    DaySchedule, HolidayDefinition, PercentComplete, PercentCompleteType, Project, ProjectId,
    ScheduleDateTime, ScheduleDuration, ScheduleMode, ScheduleTickInstant, SignedDuration,
    TimeOfDay, TimeZoneId, TimestampUtc, WbsId, Weekday, WorkingInterval, WorkingWeek,
};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use std::collections::BTreeMap;

fn ts(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> ScheduleTickInstant {
    let dt = TimestampUtc::from_ymd_hms(year, month, day, hour, min, sec)
        .expect("valid timestamp")
        .0;
    ScheduleTickInstant::from_ticks(dt.timestamp())
}

fn format_utc(inst: ScheduleTickInstant) -> String {
    DateTime::<Utc>::from_timestamp(inst.ticks(), 0)
        .expect("valid utc")
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

fn shift_08_12_13_17() -> Vec<WorkingInterval> {
    vec![
        WorkingInterval::new(TimeOfDay::hm(8, 0).unwrap(), TimeOfDay::hm(12, 0).unwrap()),
        WorkingInterval::new(TimeOfDay::hm(13, 0).unwrap(), TimeOfDay::hm(17, 0).unwrap()),
    ]
}

fn make_calendar(id: &str, tz: &str, week: WorkingWeek) -> Calendar {
    Calendar {
        calendar_id: CalendarId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-CAL").unwrap(),
        name: format!("Calendar {id}"),
        calendar_type: CalendarType::Project,
        time_zone: TimeZoneId::new(tz).unwrap(),
        default_working_week: week,
        holidays: Vec::new(),
        exceptions: Vec::new(),
        adapter_extensions: BTreeMap::new(),
    }
}

fn dummy_activity(id: &str, cal_id: Option<&str>) -> Activity {
    Activity {
        activity_id: ActivityId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-CAL").unwrap(),
        activity_code: id.to_string(),
        name: format!("Activity {id}"),
        description: None,
        wbs_id: Some(WbsId::new("WBS-1").unwrap()),
        activity_type: ActivityType::TaskDependent,
        original_duration: ScheduleDuration::from_hours(8).unwrap(),
        remaining_duration: Some(ScheduleDuration::from_hours(8).unwrap()),
        actual_duration: Some(ScheduleDuration::ZERO),
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: Some(PercentComplete::ZERO),
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: cal_id.map(|c| CalendarId::new(c).unwrap()),
        cost_account_id: None,
        budgeted_cost: CostAmount::Unknown { reason: None },
        actual_cost: CostAmount::Unknown { reason: None },
        remaining_cost: CostAmount::Unknown { reason: None },
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: BTreeMap::new(),
    }
}

fn make_project(default_cal: Option<&str>, tz: Option<&str>) -> Project {
    Project {
        project_id: ProjectId::new("PRJ-CAL").unwrap(),
        project_code: "PRJ-CAL".to_string(),
        name: "Calendar Test Project".to_string(),
        description: None,
        project_start: Some(ScheduleDateTime::date(2026, 3, 2).unwrap()),
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: default_cal.map(|c| CalendarId::new(c).unwrap()),
        base_currency: CurrencyCode::new("USD").unwrap(),
        time_zone: tz.map(|t| TimeZoneId::new(t).unwrap()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    }
}

#[test]
fn five_six_seven_day_calendars_and_multi_shift_arithmetic() {
    let cal_5d = CompiledCalendar::compile(make_calendar(
        "CAL-5D",
        "UTC",
        WorkingWeek::five_day_mon_fri(shift_08_12_13_17()),
    ))
    .unwrap();
    let cal_6d = CompiledCalendar::compile(make_calendar(
        "CAL-6D",
        "UTC",
        WorkingWeek::six_day_mon_sat(shift_08_12_13_17()),
    ))
    .unwrap();
    let cal_7d = CompiledCalendar::compile(make_calendar(
        "CAL-7D",
        "UTC",
        WorkingWeek::seven_day(shift_08_12_13_17()),
    ))
    .unwrap();

    // Friday 2026-03-06 08:00 UTC + 16 working hours (2 x 8h shifts)
    let fri_start = ts(2026, 3, 6, 8, 0, 0);
    let dur_16h = ScheduleDuration::from_hours(16).unwrap();

    // 5-day skips Sat+Sun -> finishes Mon 2026-03-09 17:00
    assert_eq!(
        format_utc(cal_5d.add_working_duration(fri_start, dur_16h).unwrap()),
        "2026-03-09 17:00:00"
    );
    // 6-day works Saturday -> finishes Sat 2026-03-07 17:00
    assert_eq!(
        format_utc(cal_6d.add_working_duration(fri_start, dur_16h).unwrap()),
        "2026-03-07 17:00:00"
    );

    // 24 working hours on 7-day works Fri + Sat + Sun -> finishes Sun 2026-03-08 17:00
    let dur_24h = ScheduleDuration::from_hours(24).unwrap();
    assert_eq!(
        format_utc(cal_7d.add_working_duration(fri_start, dur_24h).unwrap()),
        "2026-03-08 17:00:00"
    );

    // Lunch-break jump check: 10:00 + 3h = 14:00 (consumes 10..12 [2h] + 13..14 [1h])
    let mon_10 = ts(2026, 3, 2, 10, 0, 0);
    let dur_3h = ScheduleDuration::from_hours(3).unwrap();
    let finish_14 = cal_5d.add_working_duration(mon_10, dur_3h).unwrap();
    assert_eq!(format_utc(finish_14), "2026-03-02 14:00:00");
    assert_eq!(
        cal_5d.subtract_working_duration(finish_14, dur_3h).unwrap(),
        mon_10
    );

    // Exact boundary semantics on half-open [start, end):
    // 08:00 is working instant, 12:00 (lunch start) is NOT working start instant, is valid finish
    let mon_08 = ts(2026, 3, 2, 8, 0, 0);
    let mon_12 = ts(2026, 3, 2, 12, 0, 0);
    let mon_13 = ts(2026, 3, 2, 13, 0, 0);
    assert!(cal_5d.is_working_instant(mon_08).unwrap());
    assert!(!cal_5d.is_working_instant(mon_12).unwrap());
    assert!(cal_5d.is_working_finish_instant(mon_12).unwrap());
    assert!(!cal_5d.is_working_finish_instant(mon_08).unwrap());
    assert_eq!(cal_5d.next_working_instant(mon_12).unwrap(), mon_13);
    assert_eq!(
        cal_5d.previous_working_finish_instant(mon_13).unwrap(),
        mon_12
    );
}

#[test]
fn variable_weekday_shifts_holidays_recurring_exceptions_leap_year_and_cross_year() {
    let mut week_days = BTreeMap::new();
    let full_8h = vec![WorkingInterval::new(
        TimeOfDay::hm(8, 0).unwrap(),
        TimeOfDay::hm(16, 0).unwrap(),
    )];
    let half_4h = vec![WorkingInterval::new(
        TimeOfDay::hm(9, 0).unwrap(),
        TimeOfDay::hm(13, 0).unwrap(),
    )];
    for wd in [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
    ] {
        week_days.insert(wd, DaySchedule::working(full_8h.clone()));
    }
    week_days.insert(Weekday::Friday, DaySchedule::working(half_4h));
    week_days.insert(Weekday::Saturday, DaySchedule::non_working());
    week_days.insert(Weekday::Sunday, DaySchedule::non_working());

    let mut cal = make_calendar("CAL-VAR", "UTC", WorkingWeek::from_days(week_days));
    cal.holidays.push(HolidayDefinition {
        date: CalendarDate::from_ymd(2024, 1, 1).unwrap(),
        name: "New Year Day".to_string(),
        is_recurring_annual: true,
        description: None,
    });
    // Consecutive holidays: 2024-02-28 & 2024-02-29 (leap day)
    cal.holidays.push(HolidayDefinition {
        date: CalendarDate::from_ymd(2024, 2, 28).unwrap(),
        name: "Holiday Day 1".to_string(),
        is_recurring_annual: false,
        description: None,
    });
    cal.holidays.push(HolidayDefinition {
        date: CalendarDate::from_ymd(2024, 2, 29).unwrap(),
        name: "Leap Holiday".to_string(),
        is_recurring_annual: false,
        description: None,
    });
    // Working exception overriding Sunday 2024-03-03 and holiday 2026-01-01 (precedence > Holiday)
    cal.exceptions.push(CalendarException {
        start_date: CalendarDate::from_ymd(2024, 3, 3).unwrap(),
        end_date: CalendarDate::from_ymd(2024, 3, 3).unwrap(),
        kind: CalendarExceptionKind::Working,
        intervals: vec![WorkingInterval::new(
            TimeOfDay::hm(10, 0).unwrap(),
            TimeOfDay::hm(14, 0).unwrap(),
        )],
        reason: Some("Sunday Makeup Shift".to_string()),
    });
    cal.exceptions.push(CalendarException {
        start_date: CalendarDate::from_ymd(2026, 1, 1).unwrap(),
        end_date: CalendarDate::from_ymd(2026, 1, 1).unwrap(),
        kind: CalendarExceptionKind::Working,
        intervals: vec![WorkingInterval::new(
            TimeOfDay::hm(8, 0).unwrap(),
            TimeOfDay::hm(12, 0).unwrap(),
        )],
        reason: Some("Special New Year Shift".to_string()),
    });
    // Non-working exception overriding Monday 2024-03-04
    cal.exceptions.push(CalendarException {
        start_date: CalendarDate::from_ymd(2024, 3, 4).unwrap(),
        end_date: CalendarDate::from_ymd(2024, 3, 4).unwrap(),
        kind: CalendarExceptionKind::NonWorking,
        intervals: Vec::new(),
        reason: Some("Site Shutdown".to_string()),
    });

    let engine = CompiledCalendar::compile(cal).unwrap();

    // Leap year check: 2024-02-27 Tue (8h), Feb 28 Wed (holiday), Feb 29 Thu (holiday),
    // Mar 1 Fri (4h: 09-13), Mar 2 Sat (off), Mar 3 Sun (4h exception: 10-14), Mar 4 Mon (off),
    // Mar 5 Tue (8h: 08-16).
    // 14 working hours from Tue 2024-02-27 08:00: 8h (Tue) + 4h (Fri) + 2h (Sun 10-12) -> 2024-03-03 12:00
    let leap_start = ts(2024, 2, 27, 8, 0, 0);
    let dur_14h = ScheduleDuration::from_hours(14).unwrap();
    let leap_finish = engine.add_working_duration(leap_start, dur_14h).unwrap();
    assert_eq!(format_utc(leap_finish), "2024-03-03 12:00:00");
    assert!(!engine
        .is_working_date(NaiveDate::from_ymd_opt(2024, 3, 4).unwrap())
        .unwrap());

    // Recurring holiday on 2025-01-01 (Wednesday) overrides default Wednesday working day -> 0h
    assert!(!engine
        .is_working_date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap())
        .unwrap());
    // Cross-year working calculation across 2024-12-31 .. 2025-01-02
    let dec31 = ts(2024, 12, 31, 8, 0, 0); // Tue 8h
    let jan03 = ts(2025, 1, 3, 13, 0, 0); // Jan 1 holiday (0h), Jan 2 Thu (8h), Jan 3 Fri (4h)
    let cross_year = engine.working_duration_between(dec31, jan03).unwrap();
    assert_eq!(cross_year, SignedDuration::from_hours(20).unwrap());

    // Working exception beats recurring holiday on 2026-01-01
    assert!(engine
        .is_working_date(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap())
        .unwrap());
}

#[test]
fn iana_dst_spring_forward_fall_back_and_ambiguity_detection() {
    // 24h continuous calendar in America/New_York tests exact physical duration across DST!
    // 2026-03-08: spring forward 02:00 -> 03:00 (23 physical hours in the local calendar day)
    // 2026-11-01: fall back 02:00 -> 01:00 (25 physical hours in the local calendar day)
    let week_24h = WorkingWeek::seven_day(vec![WorkingInterval::new(
        TimeOfDay::MIDNIGHT_START,
        TimeOfDay::END_OF_DAY,
    )]);
    let cal_ny_24h =
        CompiledCalendar::compile(make_calendar("NY-24", "America/New_York", week_24h)).unwrap();

    // Spring-forward day 2026-03-08 has exact 23 physical hours
    let spring_intervals = cal_ny_24h
        .day_intervals(NaiveDate::from_ymd_opt(2026, 3, 8).unwrap())
        .unwrap();
    assert_eq!(spring_intervals.len(), 1);
    assert_eq!(spring_intervals[0].1 - spring_intervals[0].0, 23 * 3_600);

    // Fall-back day 2026-11-01 has exact 25 physical hours
    let fall_intervals = cal_ny_24h
        .day_intervals(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap())
        .unwrap();
    assert_eq!(fall_intervals.len(), 1);
    assert_eq!(fall_intervals[0].1 - fall_intervals[0].0, 25 * 3_600);

    // Direct DST invalid/ambiguous local instant checks
    let tz_id = TimeZoneId::new("America/New_York").unwrap();
    let tz = CompiledTimeZone::parse(&tz_id).unwrap();

    // Nonexistent time: 2026-03-08 02:30:00
    let gap_naive = NaiveDate::from_ymd_opt(2026, 3, 8)
        .unwrap()
        .and_hms_opt(2, 30, 0)
        .unwrap();
    assert!(matches!(
        tz.resolve_local(gap_naive, &tz_id),
        Err(CalendarEngineError::NonexistentLocalTime { .. })
    ));

    // Ambiguous time: 2026-11-01 01:30:00
    let ambig_naive = NaiveDate::from_ymd_opt(2026, 11, 1)
        .unwrap()
        .and_hms_opt(1, 30, 0)
        .unwrap();
    assert!(matches!(
        tz.resolve_local(ambig_naive, &tz_id),
        Err(CalendarEngineError::AmbiguousLocalTime { .. })
    ));

    // Fixed-offset and unsupported time zone checks
    assert!(CompiledTimeZone::parse(&TimeZoneId::new("+03:00").unwrap()).is_ok());
    assert!(matches!(
        CompiledTimeZone::parse(&TimeZoneId::new("Mars/OlympusMons").unwrap()),
        Err(CalendarEngineError::UnsupportedTimeZone { .. })
    ));

    // Multi-timezone UTC/Istanbul/New York comparability
    let cal_ist = CompiledCalendar::compile(make_calendar(
        "IST",
        "Europe/Istanbul",
        WorkingWeek::five_day_mon_fri(shift_08_12_13_17()),
    ))
    .unwrap();
    let mon_ist_date = ScheduleDateTime::date(2026, 3, 2).unwrap();
    let resolved_ist = cal_ist
        .resolve_schedule_date_time(&mon_ist_date, DateResolutionRole::StartBoundary, "test")
        .unwrap();
    // Istanbul is permanently UTC+03:00 -> 08:00 TRT = 05:00 UTC!
    assert_eq!(format_utc(resolved_ist), "2026-03-02 05:00:00");
}

#[test]
fn calendar_resolution_policy_precedence_and_error_cases() {
    let cal_default = make_calendar(
        "CAL-DEF",
        "UTC",
        WorkingWeek::five_day_mon_fri(shift_08_12_13_17()),
    );
    let cal_special = make_calendar(
        "CAL-SPEC",
        "UTC",
        WorkingWeek::six_day_mon_sat(shift_08_12_13_17()),
    );
    let proj_with_def = make_project(Some("CAL-DEF"), Some("UTC"));
    let registry =
        CalendarRegistry::from_parts(&proj_with_def, &[cal_default, cal_special]).unwrap();

    // Activity calendar overrides project default
    let act_custom = dummy_activity("A1", Some("CAL-SPEC"));
    assert_eq!(
        registry
            .resolve_for_activity(&act_custom)
            .unwrap()
            .calendar()
            .calendar_id
            .as_str(),
        "CAL-SPEC"
    );

    // Activity without explicit calendar inherits project default
    let act_default = dummy_activity("A2", None);
    assert_eq!(
        registry
            .resolve_for_activity(&act_default)
            .unwrap()
            .calendar()
            .calendar_id
            .as_str(),
        "CAL-DEF"
    );

    // Missing both activity calendar and project default fails closed (no silent 5d/8h fallback!)
    let proj_no_def = make_project(None, Some("UTC"));
    let reg_no_def = CalendarRegistry::from_parts(&proj_no_def, &[]).unwrap();
    assert!(matches!(
        reg_no_def.resolve_for_activity(&act_default),
        Err(CalendarEngineError::MissingActivityCalendar { .. })
    ));

    // Missing referenced calendar ID
    let act_bad = dummy_activity("A3", Some("CAL-NONEXISTENT"));
    assert!(matches!(
        registry.resolve_for_activity(&act_bad),
        Err(CalendarEngineError::CalendarNotFound { .. })
    ));

    // Strict start DateOnly on non-working Saturday fails explicitly
    let def = registry.default_calendar().unwrap();
    let sat_date = ScheduleDateTime::date(2026, 3, 7).unwrap();
    assert!(matches!(
        def.resolve_schedule_date_time(&sat_date, DateResolutionRole::StrictStartDate, "start_on"),
        Err(CalendarEngineError::ConstraintOnNonWorkingDate { .. })
    ));

    // Conflicting overlapping exceptions fail closed
    let mut bad_cal = make_calendar(
        "CAL-CONF",
        "UTC",
        WorkingWeek::five_day_mon_fri(shift_08_12_13_17()),
    );
    bad_cal.exceptions.push(CalendarException {
        start_date: CalendarDate::from_ymd(2026, 3, 2).unwrap(),
        end_date: CalendarDate::from_ymd(2026, 3, 5).unwrap(),
        kind: CalendarExceptionKind::NonWorking,
        intervals: Vec::new(),
        reason: None,
    });
    bad_cal.exceptions.push(CalendarException {
        start_date: CalendarDate::from_ymd(2026, 3, 4).unwrap(),
        end_date: CalendarDate::from_ymd(2026, 3, 6).unwrap(),
        kind: CalendarExceptionKind::Working,
        intervals: shift_08_12_13_17(),
        reason: None,
    });
    let compiled_bad = CompiledCalendar::compile(bad_cal).unwrap();
    assert!(matches!(
        compiled_bad.day_intervals(NaiveDate::from_ymd_opt(2026, 3, 4).unwrap()),
        Err(CalendarEngineError::ConflictingCalendarExceptions { .. })
    ));

    // Zero-working-day calendar fails immediately without hanging
    let mut zero_days = BTreeMap::new();
    for wd in Weekday::ALL {
        zero_days.insert(wd, DaySchedule::non_working());
    }
    let zero_cal = CompiledCalendar::compile(make_calendar(
        "ZERO",
        "UTC",
        WorkingWeek::from_days(zero_days),
    ))
    .unwrap();
    assert!(matches!(
        zero_cal.add_working_duration(
            ts(2026, 3, 2, 8, 0, 0),
            ScheduleDuration::from_hours(1).unwrap()
        ),
        Err(CalendarEngineError::NoWorkingTimeAvailable { .. })
    ));

    // Calendar project ownership mismatch
    let mut wrong_proj_cal = make_calendar(
        "CAL-OTHER",
        "UTC",
        WorkingWeek::five_day_mon_fri(shift_08_12_13_17()),
    );
    wrong_proj_cal.project_id = ProjectId::new("PRJ-OTHER").unwrap();
    assert!(matches!(
        CalendarRegistry::from_parts(&proj_no_def, &[wrong_proj_cal]),
        Err(CalendarEngineError::CalendarProjectMismatch { .. })
    ));
    let _ = NaiveDateTime::default();
}

#[test]
fn property_style_inverse_monotonicity_and_duration_laws() {
    let mut week = BTreeMap::new();
    for wd in [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
    ] {
        week.insert(wd, DaySchedule::working(shift_08_12_13_17()));
    }
    week.insert(
        Weekday::Saturday,
        DaySchedule::working(vec![WorkingInterval::new(
            TimeOfDay::hm(9, 0).unwrap(),
            TimeOfDay::hm(13, 0).unwrap(),
        )]),
    );
    week.insert(Weekday::Sunday, DaySchedule::non_working());

    let mut cal = make_calendar("PROP", "Europe/Berlin", WorkingWeek::from_days(week));
    cal.holidays.push(HolidayDefinition {
        date: CalendarDate::from_ymd(2026, 3, 25).unwrap(),
        name: "Mid Holiday".to_string(),
        is_recurring_annual: false,
        description: None,
    });
    let compiled = CompiledCalendar::compile(cal).unwrap();

    // Test across 150 deterministic combinations of starts (including non-working gaps & DST week)
    // and durations spanning 0s up to 120 hours.
    let base = ts(2026, 3, 1, 6, 0, 0).ticks();
    let mut rng_state: u64 = 0x5EED_CAFE_BABA_0072;
    let durations_sec = [
        0_i64,
        1,
        59,
        600,
        3_600,
        4 * 3_600,
        8 * 3_600,
        17 * 3_600,
        55 * 3_600,
        120 * 3_600,
    ];

    for _ in 0..40 {
        rng_state = rng_state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let offset_secs = ((rng_state >> 16) % (35 * 86_400)) as i64;
        let probe = ScheduleTickInstant::from_ticks(base + offset_secs);
        let aligned_start = compiled.next_working_instant(probe).unwrap();
        assert!(compiled.is_working_instant(aligned_start).unwrap());

        let mut prev_finish = aligned_start;
        for &d_sec in &durations_sec {
            let dur = ScheduleDuration::from_seconds(d_sec).unwrap();
            let finish = compiled.add_working_duration(aligned_start, dur).unwrap();
            assert!(finish >= prev_finish, "monotonicity violated");
            prev_finish = finish;

            let measured = compiled
                .working_duration_between(aligned_start, finish)
                .unwrap();
            assert_eq!(measured, dur.to_signed());
            assert_eq!(
                compiled
                    .working_duration_between(finish, aligned_start)
                    .unwrap(),
                dur.to_signed().checked_neg().unwrap()
            );

            if d_sec > 0 {
                assert!(compiled.is_working_finish_instant(finish).unwrap());
                let recovered = compiled.subtract_working_duration(finish, dur).unwrap();
                assert_eq!(recovered, aligned_start, "add/subtract inverse law failed");
            }
        }
    }
}
