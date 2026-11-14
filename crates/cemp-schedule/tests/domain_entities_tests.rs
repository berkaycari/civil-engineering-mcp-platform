use cemp_schedule::{
    ActivityId, CalendarDate, CalendarId, ConstraintId, CostAccountId, CostAmount, CostError,
    CriticalPathId, CurrencyCode, DependencyId, DurationUnit, ExactDecimal, PercentComplete,
    ProjectId, ResourceAssignmentId, ResourceId, ScheduleDateTime, ScheduleDuration,
    ScheduleIdError, ScheduleTimeError, SignedDuration, TimeOfDay, TimeZoneId, TimestampUtc, WbsId,
    WorkingInterval, WorkingWeek,
};
use std::collections::{BTreeSet, HashSet};

#[test]
fn id_equality_ordering_hashing_and_round_trip() {
    let p1 = ProjectId::new("PRJ-001").unwrap();
    let p2 = ProjectId::new("PRJ-002").unwrap();
    let p1_dup = ProjectId::new("PRJ-001").unwrap();

    assert_eq!(p1, p1_dup);
    assert_ne!(p1, p2);
    assert!(p1 < p2);

    let mut ordered = BTreeSet::new();
    ordered.insert(p2.clone());
    ordered.insert(p1.clone());
    assert_eq!(
        ordered.into_iter().collect::<Vec<_>>(),
        vec![p1.clone(), p2]
    );

    let mut hashed = HashSet::new();
    hashed.insert(p1.clone());
    assert!(hashed.contains(&p1_dup));

    // Round-trip serialization across all 10 ID types.
    let wbs = WbsId::generate();
    let act = ActivityId::generate();
    let dep = DependencyId::generate();
    let cal = CalendarId::generate();
    let res = ResourceId::generate();
    let asn = ResourceAssignmentId::generate();
    let cst = CostAccountId::generate();
    let con = ConstraintId::generate();
    let cp = CriticalPathId::generate();

    assert!(wbs.as_str().starts_with("WBS-"));
    assert!(act.as_str().starts_with("ACT-"));
    assert!(dep.as_str().starts_with("DEP-"));
    assert!(cal.as_str().starts_with("CAL-"));
    assert!(res.as_str().starts_with("RES-"));
    assert!(asn.as_str().starts_with("ASN-"));
    assert!(cst.as_str().starts_with("CST-"));
    assert!(con.as_str().starts_with("CON-"));
    assert!(cp.as_str().starts_with("CP-"));

    let json =
        serde_json::to_string(&(&p1, &wbs, &act, &dep, &cal, &res, &asn, &cst, &con, &cp)).unwrap();
    let decoded: (
        ProjectId,
        WbsId,
        ActivityId,
        DependencyId,
        CalendarId,
        ResourceId,
        ResourceAssignmentId,
        CostAccountId,
        ConstraintId,
        CriticalPathId,
    ) = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.0, p1);
    assert_eq!(decoded.1, wbs);
    assert_eq!(decoded.2, act);
    assert_eq!(decoded.9, cp);
}

#[test]
fn id_rejects_empty_whitespace_and_oversized() {
    assert!(matches!(
        ProjectId::new(""),
        Err(ScheduleIdError::Empty { .. })
    ));
    assert!(matches!(
        ActivityId::new("   "),
        Err(ScheduleIdError::Empty { .. })
    ));
    assert!(matches!(
        WbsId::new(" WBS-1"),
        Err(ScheduleIdError::UntrimmedWhitespace { .. })
    ));
    assert!(matches!(
        CalendarId::new("CAL 1"),
        Err(ScheduleIdError::InvalidCharacters { .. })
    ));
    let long_id = "A".repeat(200);
    assert!(matches!(
        ResourceId::new(long_id),
        Err(ScheduleIdError::TooLong { .. })
    ));
}

#[test]
fn duration_integer_ticks_explicit_units_and_overflow_checks() {
    let two_hours = ScheduleDuration::from_hours(2).unwrap();
    assert_eq!(two_hours.ticks(), 7_200);

    let thirty_mins = ScheduleDuration::from_minutes(30).unwrap();
    assert_eq!(thirty_mins.ticks(), 1_800);

    let sum = two_hours.checked_add(thirty_mins).unwrap();
    assert_eq!(sum.ticks(), 9_000);

    // Explicit workday requires explicit minutes_per_workday (never hardcoded 8h).
    let ten_hour_day = ScheduleDuration::from_unit(
        2,
        DurationUnit::ExplicitWorkdays {
            minutes_per_workday: 600,
        },
    )
    .unwrap();
    assert_eq!(ten_hour_day.ticks(), 72_000);

    let cal_day = ScheduleDuration::from_unit(1, DurationUnit::CalendarDays24h).unwrap();
    assert_eq!(cal_day.ticks(), 86_400);
    assert_ne!(cal_day, ten_hour_day);

    assert_eq!(
        ScheduleDuration::from_seconds(-1),
        Err(ScheduleTimeError::NegativeDuration { ticks: -1 })
    );
    assert_eq!(
        ScheduleDuration::from_hours(i64::MAX),
        Err(ScheduleTimeError::ArithmeticOverflow)
    );

    let lead = SignedDuration::from_hours(-4).unwrap();
    assert!(lead.is_negative());
    assert_eq!(lead.ticks(), -14_400);
    assert!(lead.try_to_non_negative().is_err());
}

#[test]
fn date_time_representations_stay_explicit_and_distinguished() {
    let date_only = ScheduleDateTime::date(2026, 11, 14).unwrap();
    let local_ist = ScheduleDateTime::local(
        2026,
        11,
        14,
        8,
        30,
        0,
        Some(TimeZoneId::new("Europe/Istanbul").unwrap()),
    )
    .unwrap();
    let utc = ScheduleDateTime::utc(2026, 11, 14, 5, 30, 0).unwrap();

    // Incompatible representations never silently coerce or compare.
    assert_eq!(
        date_only.try_compare(&utc),
        Err(ScheduleTimeError::IncompatibleDateTimeComparison)
    );
    assert_eq!(
        local_ist.try_compare(&utc),
        Err(ScheduleTimeError::IncompatibleDateTimeComparison)
    );

    let d_later = ScheduleDateTime::date(2026, 11, 15).unwrap();
    assert!(date_only.try_compare(&d_later).unwrap().is_lt());

    let tz_err = TimeZoneId::new("Europe / Istanbul");
    assert!(matches!(tz_err, Err(ScheduleTimeError::InvalidTimeZone(_))));
    let _ts = TimestampUtc::from_ymd_hms(2026, 11, 14, 12, 0, 0).unwrap();
    let _cd = CalendarDate::from_ymd(2026, 11, 14).unwrap();
}

#[test]
fn exact_decimal_money_and_unknown_vs_zero_cost_semantics() {
    // Classic 0.1 + 0.2 == 0.3 exactness without IEEE-754 drift.
    let a = ExactDecimal::parse("0.1").unwrap();
    let b = ExactDecimal::parse("0.2").unwrap();
    let c = ExactDecimal::parse("0.3").unwrap();
    assert_eq!(a.checked_add(b).unwrap(), c);
    assert_eq!(a.checked_add(b).unwrap().to_string(), "0.3");

    // Trailing zeros normalize cleanly.
    assert_eq!(
        ExactDecimal::parse("1250.500").unwrap(),
        ExactDecimal::parse("1250.5").unwrap()
    );
    assert_eq!(ExactDecimal::parse("-0.00").unwrap(), ExactDecimal::ZERO);

    // Reject NaN, inf, scientific notation, invalid text.
    assert!(matches!(
        ExactDecimal::parse("NaN"),
        Err(CostError::InvalidDecimal(_))
    ));
    assert!(matches!(
        ExactDecimal::parse("inf"),
        Err(CostError::InvalidDecimal(_))
    ));
    assert!(matches!(
        ExactDecimal::parse("1e5"),
        Err(CostError::InvalidDecimal(_))
    ));

    let usd = CurrencyCode::new("USD").unwrap();
    assert!(matches!(
        CurrencyCode::new("usd"),
        Err(CostError::InvalidCurrency(_))
    ));
    assert!(matches!(
        CurrencyCode::new("US"),
        Err(CostError::InvalidCurrency(_))
    ));

    let known_zero = CostAmount::known_zero(usd);
    let unknown = CostAmount::unknown_with_reason("Pending tender quote");
    assert_ne!(known_zero, unknown);
    assert!(known_zero.is_known());
    assert!(known_zero.is_known_zero());
    assert!(!unknown.is_known());
    assert!(unknown.is_unknown());
    assert!(!unknown.is_known_zero());

    let p = PercentComplete::parse("33.25").unwrap();
    assert!(p.is_within_bounds());
    let over = PercentComplete::parse("100.01").unwrap();
    assert!(!over.is_within_bounds());
}

#[test]
fn calendar_working_week_presets_and_time_of_day() {
    let morning = WorkingInterval::new(TimeOfDay::hm(8, 0).unwrap(), TimeOfDay::hm(12, 0).unwrap());
    let afternoon =
        WorkingInterval::new(TimeOfDay::hm(13, 0).unwrap(), TimeOfDay::hm(17, 0).unwrap());
    let five_day = WorkingWeek::five_day_mon_fri(vec![morning, afternoon]);
    let six_day = WorkingWeek::six_day_mon_sat(vec![morning, afternoon]);
    let seven_day = WorkingWeek::seven_day(vec![WorkingInterval::new(
        TimeOfDay::MIDNIGHT_START,
        TimeOfDay::END_OF_DAY,
    )]);

    assert_eq!(five_day.days.values().filter(|d| d.is_working).count(), 5);
    assert_eq!(six_day.days.values().filter(|d| d.is_working).count(), 6);
    assert_eq!(seven_day.days.values().filter(|d| d.is_working).count(), 7);
    assert_eq!(TimeOfDay::END_OF_DAY.to_seconds_of_day().unwrap(), 86_400);
    assert!(TimeOfDay::new(24, 1, 0).is_err());

    // Different intervals per weekday (e.g., Friday half-day).
    let mut custom = five_day;
    custom.days.insert(
        cemp_schedule::Weekday::Friday,
        cemp_schedule::DaySchedule::working(vec![morning]),
    );
    assert_eq!(
        custom
            .days
            .get(&cemp_schedule::Weekday::Monday)
            .unwrap()
            .intervals
            .len(),
        2
    );
    assert_eq!(
        custom
            .days
            .get(&cemp_schedule::Weekday::Friday)
            .unwrap()
            .intervals
            .len(),
        1
    );
}

#[test]
fn exact_decimal_hash_subtraction_multiplication_and_json_schema() {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let d1 = ExactDecimal::from_scaled(1050, 2).unwrap();
    let d2 = ExactDecimal::parse("10.5").unwrap();
    assert_eq!(d1, d2);

    let hash_of = |d: ExactDecimal| {
        let mut h = DefaultHasher::new();
        d.hash(&mut h);
        h.finish()
    };
    assert_eq!(hash_of(d1), hash_of(d2));

    let qty = ExactDecimal::parse("12.5").unwrap();
    let unit_price = ExactDecimal::parse("40.20").unwrap();
    let total = qty.checked_mul(unit_price).unwrap();
    assert_eq!(total, ExactDecimal::parse("502.5").unwrap());
    let delta = total
        .checked_sub(ExactDecimal::parse("500").unwrap())
        .unwrap();
    assert_eq!(delta, ExactDecimal::parse("2.5").unwrap());

    // Ensure JSON schema generation works cleanly for the aggregate model.
    let schema = schemars::schema_for!(cemp_schedule::ScheduleModel);
    let schema_json = serde_json::to_string(&schema).unwrap();
    assert!(schema_json.contains("ScheduleModel"));
}
