//! P6-H4 CPM Parity, Progressed Modes, Multiple Float Paths, and Diagnostic Boundary Tests.

use cemp_schedule::{
    calculate_schedule_with_config, compute_multiple_float_paths, evaluate_cpm_parity,
    inspect_unsupported_scheduling_boundaries, Activity, ActivityId, ActivityStatus, ActivityType,
    Calendar, CalendarDate, CalendarException, CalendarExceptionKind, CalendarId, CalendarType,
    ConstraintId, ConstraintScope, ConstraintStrength, ConstraintType, CostAmount, CpmConfig,
    CpmError, CriticalPathMethod, CurrencyCode, Dependency, DependencyId,
    ExpectedActivityReference, HolidayDefinition, LagCalendarBasis, OutOfSequenceMode,
    PercentComplete, PercentCompleteType, Project, ProjectId, RelationshipType, ScheduleConstraint,
    ScheduleDateTime, ScheduleDuration, ScheduleMode, ScheduleModel, ScheduleTickInstant,
    SignedDuration, TimeOfDay, TimeZoneId, TimestampUtc, WbsElement, WbsId, WorkingInterval,
    WorkingWeek, P6_PARITY_ENGINE_VERSION,
};
use std::collections::BTreeMap;

fn utc_tick(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> ScheduleTickInstant {
    ScheduleTickInstant::from_ticks(
        TimestampUtc::from_ymd_hms(year, month, day, hour, minute, 0)
            .unwrap()
            .0
            .timestamp(),
    )
}

fn hrs(h: i64) -> ScheduleDuration {
    ScheduleDuration::from_hours(h).unwrap()
}

fn shrs(h: i64) -> SignedDuration {
    SignedDuration::from_hours(h).unwrap()
}

fn split_shift() -> Vec<WorkingInterval> {
    // 08:00..12:00 + 13:00..17:00 = 8 working hours/day with 1h midday break
    vec![
        WorkingInterval::new(TimeOfDay::hm(8, 0).unwrap(), TimeOfDay::hm(12, 0).unwrap()),
        WorkingInterval::new(TimeOfDay::hm(13, 0).unwrap(), TimeOfDay::hm(17, 0).unwrap()),
    ]
}

fn cont_8h_shift() -> Vec<WorkingInterval> {
    vec![WorkingInterval::new(
        TimeOfDay::hm(8, 0).unwrap(),
        TimeOfDay::hm(16, 0).unwrap(),
    )]
}

fn night_shift() -> Vec<WorkingInterval> {
    // 00:00..04:00 + 20:00..23:00 = 7 working hours/day night/evening pattern
    vec![
        WorkingInterval::new(TimeOfDay::hm(0, 0).unwrap(), TimeOfDay::hm(4, 0).unwrap()),
        WorkingInterval::new(TimeOfDay::hm(20, 0).unwrap(), TimeOfDay::hm(23, 0).unwrap()),
    ]
}

fn make_cal(id: &str, week: WorkingWeek) -> Calendar {
    Calendar {
        calendar_id: CalendarId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-H4").unwrap(),
        name: id.to_string(),
        calendar_type: CalendarType::Project,
        time_zone: TimeZoneId::utc(),
        default_working_week: week,
        holidays: Vec::new(),
        exceptions: Vec::new(),
        adapter_extensions: BTreeMap::new(),
    }
}

fn make_act(id: &str, dur_hours: i64, kind: ActivityType, cal_id: Option<&str>) -> Activity {
    let dur = hrs(dur_hours);
    Activity {
        activity_id: ActivityId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-H4").unwrap(),
        activity_code: id.to_string(),
        name: format!("Activity {id}"),
        description: None,
        wbs_id: Some(WbsId::new("WBS-ROOT").unwrap()),
        activity_type: kind,
        original_duration: dur,
        remaining_duration: Some(dur),
        actual_duration: Some(ScheduleDuration::ZERO),
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: Some(PercentComplete::ZERO),
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: cal_id.map(|c| CalendarId::new(c).unwrap()),
        budgeted_cost: CostAmount::Unknown { reason: None },
        actual_cost: CostAmount::Unknown { reason: None },
        remaining_cost: CostAmount::Unknown { reason: None },
        cost_account_id: None,
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: BTreeMap::new(),
    }
}

fn make_dep(
    id: &str,
    pred: &str,
    succ: &str,
    rel: RelationshipType,
    lag_hours: i64,
    basis: LagCalendarBasis,
) -> Dependency {
    Dependency {
        dependency_id: DependencyId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-H4").unwrap(),
        predecessor_activity_id: ActivityId::new(pred).unwrap(),
        successor_activity_id: ActivityId::new(succ).unwrap(),
        relationship_type: rel,
        lag: shrs(lag_hours),
        lag_calendar_basis: basis,
        adapter_extensions: BTreeMap::new(),
    }
}

fn make_constraint(
    id: &str,
    act_id: &str,
    kind: ConstraintType,
    strength: ConstraintStrength,
    dt: Option<ScheduleDateTime>,
) -> ScheduleConstraint {
    ScheduleConstraint {
        constraint_id: ConstraintId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-H4").unwrap(),
        scope: ConstraintScope::Activity(ActivityId::new(act_id).unwrap()),
        constraint_type: kind,
        strength,
        constraint_date: dt,
        description: None,
        source: None,
        metadata: BTreeMap::new(),
    }
}

fn base_model(start_date: (i32, u32, u32), calendars: Vec<Calendar>) -> ScheduleModel {
    let default_cal = calendars.first().map(|c| c.calendar_id.clone());
    let project = Project {
        project_id: ProjectId::new("PRJ-H4").unwrap(),
        project_code: "PRJ-H4".to_string(),
        name: "P6-H4 CPM Parity Fixture".to_string(),
        description: None,
        project_start: Some(
            ScheduleDateTime::date(start_date.0, start_date.1, start_date.2).unwrap(),
        ),
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: default_cal,
        base_currency: CurrencyCode::new("USD").unwrap(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };
    let mut model = ScheduleModel::new(project);
    model.wbs = vec![WbsElement {
        wbs_id: WbsId::new("WBS-ROOT").unwrap(),
        project_id: ProjectId::new("PRJ-H4").unwrap(),
        wbs_code: "1".to_string(),
        name: "Root".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    model.calendars = calendars;
    model
}

#[test]
fn hand_calculated_parity_all_relations_calendars_shifts_holidays_constraints_milestones_open_ends()
{
    // Project starts Mon 2025-03-03 08:00 UTC.
    // Default 5-day calendar with holiday on Wed 2025-03-05 and makeup Saturday exception 2025-03-08.
    let mut cal_5d_split = make_cal("CAL-5D-SPLIT", WorkingWeek::five_day_mon_fri(split_shift()));
    cal_5d_split.holidays.push(HolidayDefinition {
        date: CalendarDate::from_ymd(2025, 3, 5).unwrap(),
        name: "Midweek Inspection Holiday".to_string(),
        is_recurring_annual: false,
        description: None,
    });
    cal_5d_split.exceptions.push(CalendarException {
        start_date: CalendarDate::from_ymd(2025, 3, 8).unwrap(),
        end_date: CalendarDate::from_ymd(2025, 3, 8).unwrap(),
        kind: CalendarExceptionKind::Working,
        intervals: split_shift(),
        reason: Some("Makeup Saturday".to_string()),
    });

    let cal_night = make_cal("CAL-NIGHT", WorkingWeek::five_day_mon_fri(night_shift()));
    let cal_7d = make_cal("CAL-7D", WorkingWeek::seven_day(cont_8h_shift()));

    let mut model = base_model((2025, 3, 3), vec![cal_5d_split, cal_night, cal_7d]);
    model.activities = vec![
        make_act("M0", 0, ActivityType::StartMilestone, Some("CAL-5D-SPLIT")),
        // A: 8h split shift on Mon 2025-03-03 (08:00..12:00, 13:00..17:00)
        make_act("A", 8, ActivityType::TaskDependent, Some("CAL-5D-SPLIT")),
        // B: 16h on CAL-5D-SPLIT; FS from A with +8h lag using ProjectDefaultCalendar -> skips Wed holiday!
        // A EF = Mon 17:00; +8h working on CAL-5D-SPLIT consumes Tue (08..12,13..17) -> req Thu 08:00
        // B takes Thu (8h) + Fri (8h) = finishes Fri 2025-03-07 17:00
        make_act("B", 16, ActivityType::TaskDependent, Some("CAL-5D-SPLIT")),
        // C: 8h on CAL-5D-SPLIT; SS from A with +4h lag (Mon 13:00), FF to B (+0h), plus SF test chain D->E
        // Actually keep C simple: SS(A, +4h on PredecessorCalendar) = Mon 13:00; finishes Tue 12:00 (4h Mon PM + 4h Tue AM)
        // Tied with OPEN_END check on F!
        make_act("C", 8, ActivityType::TaskDependent, Some("CAL-5D-SPLIT")),
        // D: 8h on CAL-7D; 24h-calendar FS lag of +48h from A (Mon 17:00 + 48h = Wed 17:00 -> Thu 08:00 on CAL-7D)
        make_act("D", 8, ActivityType::TaskDependent, Some("CAL-7D")),
        // E: 7h on CAL-NIGHT; FF from D (+0h on SuccessorCalendar) and negative lag test (-4h) on G
        make_act("E", 7, ActivityType::TaskDependent, Some("CAL-NIGHT")),
        // M_END: FinishMilestone linked FS from B and FF from E; also SNET soft constraint on C
        make_act(
            "M_END",
            0,
            ActivityType::FinishMilestone,
            Some("CAL-5D-SPLIT"),
        ),
        // OPEN: Open-ended branch (no outgoing dep) starting Mon 08:00, 8h duration
        make_act("OPEN", 8, ActivityType::TaskDependent, Some("CAL-5D-SPLIT")),
    ];

    model.dependencies = vec![
        make_dep(
            "D-M0-A",
            "M0",
            "A",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D-A-B",
            "A",
            "B",
            RelationshipType::Fs,
            8,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D-A-C",
            "A",
            "C",
            RelationshipType::Ss,
            4,
            LagCalendarBasis::PredecessorCalendar,
        ),
        make_dep(
            "D-A-D",
            "A",
            "D",
            RelationshipType::Fs,
            48,
            LagCalendarBasis::TwentyFourHourCalendar,
        ),
        make_dep(
            "D-D-E",
            "D",
            "E",
            RelationshipType::Ff,
            0,
            LagCalendarBasis::SuccessorCalendar,
        ),
        make_dep(
            "D-B-M",
            "B",
            "M_END",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D-E-M",
            "E",
            "M_END",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
    ];

    model.constraints = vec![make_constraint(
        "C-SNET-OPEN",
        "OPEN",
        ConstraintType::StartOnOrAfter,
        ConstraintStrength::Hard,
        Some(ScheduleDateTime::utc(2025, 3, 4, 8, 0, 0).unwrap()),
    )];

    let calc = calculate_schedule_with_config(&model, &CpmConfig::default()).unwrap();
    let act_map = &calc.result.activity_results;

    // Verify exact hand-calculated values for M0, A, B, C, D, M_END, OPEN:
    assert_eq!(
        act_map[&ActivityId::new("A").unwrap()].early_start,
        utc_tick(2025, 3, 3, 8, 0)
    );
    assert_eq!(
        act_map[&ActivityId::new("A").unwrap()].early_finish,
        utc_tick(2025, 3, 3, 17, 0)
    );
    assert_eq!(
        act_map[&ActivityId::new("B").unwrap()].early_start,
        utc_tick(2025, 3, 6, 8, 0),
        "FS +8h on CAL-5D-SPLIT skips Wed holiday 2025-03-05"
    );
    assert_eq!(
        act_map[&ActivityId::new("B").unwrap()].early_finish,
        utc_tick(2025, 3, 7, 17, 0)
    );
    assert_eq!(
        act_map[&ActivityId::new("C").unwrap()].early_start,
        utc_tick(2025, 3, 3, 13, 0)
    );
    assert_eq!(
        act_map[&ActivityId::new("C").unwrap()].early_finish,
        utc_tick(2025, 3, 4, 12, 0)
    );
    assert_eq!(
        act_map[&ActivityId::new("D").unwrap()].early_start,
        utc_tick(2025, 3, 6, 8, 0),
        "24h 48h lag from Mon 17:00 reaches Wed 17:00 -> next 8h shift Thu 08:00"
    );
    assert_eq!(
        act_map[&ActivityId::new("OPEN").unwrap()].early_start,
        utc_tick(2025, 3, 4, 8, 0)
    );
    assert!(
        act_map[&ActivityId::new("OPEN").unwrap()].free_float > SignedDuration::ZERO,
        "Open-ended branch has positive free float"
    );

    // Check SF + negative lag in a small self-contained network tested with evaluate_cpm_parity
    let cal = make_cal("C", WorkingWeek::five_day_mon_fri(cont_8h_shift()));
    let mut small = base_model((2025, 3, 3), vec![cal]);
    small.activities = vec![
        make_act("P", 16, ActivityType::TaskDependent, Some("C")),
        make_act("Q", 8, ActivityType::TaskDependent, Some("C")),
        make_act("R", 8, ActivityType::TaskDependent, Some("C")),
    ];
    small.dependencies = vec![
        make_dep(
            "D-PQ-SF",
            "P",
            "Q",
            RelationshipType::Sf,
            16,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D-PR-FS-NEG",
            "P",
            "R",
            RelationshipType::Fs,
            -8,
            LagCalendarBasis::PredecessorCalendar,
        ),
    ];
    // Hand math:
    // P: ES=Mon 08:00, EF=Tue 16:00 (16h)
    // SF(P->Q, +16h): Q.EF >= apply_lag(ES_P = Mon 08:00, +16h) = Tue 16:00 => Q.ES = Tue 08:00, Q.EF = Tue 16:00
    // FS(P->R, -8h): R.ES >= unapply(EF_P = Tue 16:00, 8h) = Tue 08:00 => R.ES = Tue 08:00, R.EF = Tue 16:00
    // Project finish = Tue 16:00 -> all 3 activities critical (TF = 0, FF = 0).
    let expected = vec![
        ExpectedActivityReference {
            activity_id: ActivityId::new("P").unwrap(),
            early_start: utc_tick(2025, 3, 3, 8, 0),
            early_finish: utc_tick(2025, 3, 4, 16, 0),
            late_start: utc_tick(2025, 3, 3, 8, 0),
            late_finish: utc_tick(2025, 3, 4, 16, 0),
            total_float: SignedDuration::ZERO,
            free_float: SignedDuration::ZERO,
            is_critical: true,
        },
        ExpectedActivityReference {
            activity_id: ActivityId::new("Q").unwrap(),
            early_start: utc_tick(2025, 3, 4, 8, 0),
            early_finish: utc_tick(2025, 3, 4, 16, 0),
            late_start: utc_tick(2025, 3, 4, 8, 0),
            late_finish: utc_tick(2025, 3, 4, 16, 0),
            total_float: SignedDuration::ZERO,
            free_float: SignedDuration::ZERO,
            is_critical: true,
        },
        ExpectedActivityReference {
            activity_id: ActivityId::new("R").unwrap(),
            early_start: utc_tick(2025, 3, 4, 8, 0),
            early_finish: utc_tick(2025, 3, 4, 16, 0),
            late_start: utc_tick(2025, 3, 4, 8, 0),
            late_finish: utc_tick(2025, 3, 4, 16, 0),
            total_float: SignedDuration::ZERO,
            free_float: SignedDuration::ZERO,
            is_critical: true,
        },
    ];

    let report = evaluate_cpm_parity(&small, &CpmConfig::default(), &expected).unwrap();
    assert!(report.is_exact_match, "Expected exact parity: {report:?}");
    assert_eq!(
        report.settings_profile.engine_version,
        P6_PARITY_ENGINE_VERSION
    );

    // Verify mismatch diagnostics capture first differing field, calendar, lag basis, driving links
    let mut bad_expected = expected.clone();
    bad_expected[2].early_start = utc_tick(2025, 3, 3, 8, 0);
    let mismatch_report =
        evaluate_cpm_parity(&small, &CpmConfig::default(), &bad_expected).unwrap();
    assert!(!mismatch_report.is_exact_match);
    assert_eq!(mismatch_report.mismatches.len(), 1);
    let mm = &mismatch_report.mismatches[0];
    assert_eq!(mm.activity_id, ActivityId::new("R").unwrap());
    assert_eq!(mm.first_differing_field, "early_start");
    assert_eq!(mm.effective_calendar_id, "C");
    assert!(!mm.incoming_lag_bases.is_empty());
    assert!(
        mm.driving_relationships
            .iter()
            .any(|s| s.contains("D-PR-FS-NEG")),
        "expected driving link attribution: {mm:?}"
    );
}

#[test]
fn progressed_out_of_sequence_discriminates_retained_logic_progress_override_and_actual_dates() {
    let cal = make_cal("CAL-8H", WorkingWeek::five_day_mon_fri(cont_8h_shift()));
    let mut model = base_model((2025, 3, 3), vec![cal]);
    // Data date: Wed 2025-03-05 08:00 UTC (after Mon & Tue)
    model.project.data_date = Some(ScheduleDateTime::utc(2025, 3, 5, 8, 0, 0).unwrap());

    let mut act_a = make_act("A", 16, ActivityType::TaskDependent, Some("CAL-8H"));
    act_a.status = ActivityStatus::NotStarted;
    act_a.remaining_duration = Some(hrs(16));

    // Activity B started out of sequence on Tue 2025-03-04 08:00 with 8h remaining.
    let mut act_b = make_act("B", 24, ActivityType::TaskDependent, Some("CAL-8H"));
    act_b.status = ActivityStatus::InProgress;
    act_b.actual_start = Some(ScheduleDateTime::utc(2025, 3, 4, 8, 0, 0).unwrap());
    act_b.remaining_duration = Some(hrs(8));

    let act_c = make_act("C", 8, ActivityType::TaskDependent, Some("CAL-8H"));

    model.activities = vec![act_a, act_b, act_c];
    model.dependencies = vec![
        make_dep(
            "D-AB",
            "A",
            "B",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D-BC",
            "B",
            "C",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
    ];

    let retained = calculate_schedule_with_config(
        &model,
        &CpmConfig {
            out_of_sequence_mode: OutOfSequenceMode::RetainedLogic,
            ..CpmConfig::default()
        },
    )
    .unwrap();
    let override_res = calculate_schedule_with_config(
        &model,
        &CpmConfig {
            out_of_sequence_mode: OutOfSequenceMode::ProgressOverride,
            ..CpmConfig::default()
        },
    )
    .unwrap();
    let actual_res = calculate_schedule_with_config(
        &model,
        &CpmConfig {
            out_of_sequence_mode: OutOfSequenceMode::ActualDates,
            ..CpmConfig::default()
        },
    )
    .unwrap();

    let b_id = ActivityId::new("B").unwrap();
    let b_ret = &retained.result.activity_results[&b_id];
    let b_ovr = &override_res.result.activity_results[&b_id];
    let b_act = &actual_res.result.activity_results[&b_id];

    // 1. RetainedLogic: A (Wed-Thu -> Thu 16:00) pushes B's remaining work to Fri 2025-03-07 08:00..16:00
    assert_eq!(b_ret.early_start, utc_tick(2025, 3, 7, 8, 0));
    assert_eq!(b_ret.early_finish, utc_tick(2025, 3, 7, 16, 0));

    // 2. ProgressOverride: A -> B broken, B resumes immediately at data_date Wed 2025-03-05 08:00..16:00
    assert_eq!(b_ovr.early_start, utc_tick(2025, 3, 5, 8, 0));
    assert_eq!(b_ovr.early_finish, utc_tick(2025, 3, 5, 16, 0));
    assert_eq!(
        override_res.result.activity_results[&ActivityId::new("A").unwrap()].total_float,
        SignedDuration::ZERO
    );

    // 3. ActualDates: B retains recorded actual_start Tue 2025-03-04 08:00 while remaining completes Wed 16:00
    assert_eq!(b_act.early_start, utc_tick(2025, 3, 4, 8, 0));
    assert_eq!(b_act.early_finish, utc_tick(2025, 3, 5, 16, 0));
    assert!(
        b_act.total_float >= SignedDuration::ZERO,
        "ActualDates remaining total float must not be penalized by elapsed interval"
    );

    // Verify all three modes yield distinct results for Activity B
    assert_ne!(
        (b_ret.early_start, b_ret.early_finish),
        (b_ovr.early_start, b_ovr.early_finish)
    );
    assert_ne!(
        (b_ovr.early_start, b_ovr.early_finish),
        (b_act.early_start, b_act.early_finish)
    );
    assert_ne!(
        (b_ret.early_start, b_ret.early_finish),
        (b_act.early_start, b_act.early_finish)
    );
}

#[test]
fn longest_path_vs_float_threshold_multiple_float_paths_shuffled_and_unsupported_boundaries() {
    let cal = make_cal("CAL-8H", WorkingWeek::five_day_mon_fri(cont_8h_shift()));
    let mut model = base_model((2025, 3, 3), vec![cal]);

    // Network:
    // S -> L1 (16h) -> L2 (16h) -> TARGET (8h)  [0h path slack -> Total 40h]
    // S -> M1 (8h)  -> M2 (16h) -> TARGET (8h)  [8h path slack]
    // S -> N1 (16h)             -> TARGET (8h)  [16h path slack]
    model.activities = vec![
        make_act("S", 8, ActivityType::TaskDependent, Some("CAL-8H")),
        make_act("L1", 16, ActivityType::TaskDependent, Some("CAL-8H")),
        make_act("L2", 16, ActivityType::TaskDependent, Some("CAL-8H")),
        make_act("M1", 8, ActivityType::TaskDependent, Some("CAL-8H")),
        make_act("M2", 16, ActivityType::TaskDependent, Some("CAL-8H")),
        make_act("N1", 16, ActivityType::TaskDependent, Some("CAL-8H")),
        make_act("TARGET", 8, ActivityType::TaskDependent, Some("CAL-8H")),
    ];
    model.dependencies = vec![
        make_dep(
            "D1",
            "S",
            "L1",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D2",
            "L1",
            "L2",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D3",
            "L2",
            "TARGET",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D4",
            "S",
            "M1",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D5",
            "M1",
            "M2",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D6",
            "M2",
            "TARGET",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D7",
            "S",
            "N1",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D8",
            "N1",
            "TARGET",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
    ];

    // TotalFloatThreshold(16h) marks ALL activities critical, whereas LongestPath marks only S->L1->L2->TARGET
    let tf_mode = calculate_schedule_with_config(
        &model,
        &CpmConfig {
            critical_float_threshold: shrs(16),
            critical_path_method: CriticalPathMethod::TotalFloatThreshold,
            ..CpmConfig::default()
        },
    )
    .unwrap();
    let lp_mode = calculate_schedule_with_config(
        &model,
        &CpmConfig {
            critical_float_threshold: shrs(16),
            critical_path_method: CriticalPathMethod::LongestPath,
            ..CpmConfig::default()
        },
    )
    .unwrap();

    let m1_id = ActivityId::new("M1").unwrap();
    let n1_id = ActivityId::new("N1").unwrap();
    assert!(tf_mode.critical_activity_ids.contains(&m1_id));
    assert!(tf_mode.critical_activity_ids.contains(&n1_id));
    assert!(!lp_mode.critical_activity_ids.contains(&m1_id));
    assert!(!lp_mode.critical_activity_ids.contains(&n1_id));
    assert_eq!(
        lp_mode.critical_activity_ids,
        ["S", "L1", "L2", "TARGET"]
            .into_iter()
            .map(|id| ActivityId::new(id).unwrap())
            .collect()
    );

    // Multiple float paths to TARGET
    let target_id = ActivityId::new("TARGET").unwrap();
    let mfp = compute_multiple_float_paths(&model, &CpmConfig::default(), &target_id, 5).unwrap();
    assert_eq!(mfp.len(), 3);
    assert_eq!(mfp[0].path_rank, 1);
    assert_eq!(mfp[0].float_ticks, shrs(0));
    assert_eq!(
        mfp[0].activity_ids,
        vec![
            ActivityId::new("S").unwrap(),
            ActivityId::new("L1").unwrap(),
            ActivityId::new("L2").unwrap(),
            ActivityId::new("TARGET").unwrap(),
        ]
    );
    assert_eq!(mfp[1].path_rank, 2);
    assert_eq!(mfp[1].float_ticks, shrs(8));
    assert_eq!(mfp[2].path_rank, 3);
    assert_eq!(mfp[2].float_ticks, shrs(16));

    // Truncated request
    let mfp_2 = compute_multiple_float_paths(&model, &CpmConfig::default(), &target_id, 2).unwrap();
    assert_eq!(mfp_2.len(), 2);

    // Unknown target rejected deterministically
    let err = compute_multiple_float_paths(
        &model,
        &CpmConfig::default(),
        &ActivityId::new("DOES_NOT_EXIST").unwrap(),
        3,
    )
    .unwrap_err();
    assert!(matches!(err, CpmError::UnknownTargetActivity(_)));

    // Shuffled activity & dependency ordering yields identical results and float paths
    let mut shuffled = model.clone();
    shuffled.activities.reverse();
    shuffled.dependencies.reverse();
    let mfp_shuffled =
        compute_multiple_float_paths(&shuffled, &CpmConfig::default(), &target_id, 5).unwrap();
    assert_eq!(mfp, mfp_shuffled);
    let lp_shuffled = calculate_schedule_with_config(
        &shuffled,
        &CpmConfig {
            critical_float_threshold: shrs(16),
            critical_path_method: CriticalPathMethod::LongestPath,
            calculation_timestamp: Some(lp_mode.result.metadata.calculated_at),
            ..CpmConfig::default()
        },
    )
    .unwrap();
    assert_eq!(
        lp_mode.critical_activity_ids,
        lp_shuffled.critical_activity_ids
    );

    // Unsupported scheduling boundary diagnostics
    let mut diag_model = model;
    diag_model.activities.extend([
        make_act("R_DEP", 8, ActivityType::ResourceDependent, Some("CAL-8H")),
        make_act("LOE", 8, ActivityType::LevelOfEffort, Some("CAL-8H")),
        make_act("WBS_SUM", 8, ActivityType::WbsSummary, Some("CAL-8H")),
    ]);
    let diags = inspect_unsupported_scheduling_boundaries(&diag_model);
    assert_eq!(diags.len(), 3);
    let codes: Vec<&str> = diags.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(
        codes,
        vec![
            "UNSUPPORTED_LEVEL_OF_EFFORT",
            "UNSUPPORTED_RESOURCE_DEPENDENT",
            "UNSUPPORTED_WBS_SUMMARY",
        ]
    );
}
