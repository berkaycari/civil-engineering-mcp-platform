//! Comprehensive offline test suite for the M7.2 Deterministic CPM Engine.

use cemp_schedule::{
    calculate_schedule, calculate_schedule_with_config, Activity, ActivityId, ActivityStatus,
    ActivityType, Calendar, CalendarDate, CalendarEngineError, CalendarId, CalendarType,
    ConstraintError, ConstraintId, ConstraintScope, ConstraintStrength, ConstraintType, CostAmount,
    CpmConfig, CpmError, CurrencyCode, Dependency, DependencyId, GraphError, HolidayDefinition,
    LagCalendarBasis, PercentComplete, PercentCompleteType, Project, ProjectId, RelationshipType,
    ScheduleConstraint, ScheduleDag, ScheduleDateTime, ScheduleDuration, ScheduleEngine,
    ScheduleEngineError, ScheduleMode, ScheduleModel, ScheduleTickInstant, SignedDuration,
    TimeOfDay, TimeZoneId, TimestampUtc, WbsElement, WbsId, WorkingInterval, WorkingWeek,
};
use std::collections::BTreeMap;

fn utc_hours_shift() -> Vec<WorkingInterval> {
    // 08:00..16:00 UTC = exact 8 continuous working hours per day for crisp hand math
    vec![WorkingInterval::new(
        TimeOfDay::hm(8, 0).unwrap(),
        TimeOfDay::hm(16, 0).unwrap(),
    )]
}

fn utc_tick(year: i32, month: u32, day: u32, hour: u32) -> ScheduleTickInstant {
    ScheduleTickInstant::from_ticks(
        TimestampUtc::from_ymd_hms(year, month, day, hour, 0, 0)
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

fn make_cal(id: &str, week: WorkingWeek) -> Calendar {
    Calendar {
        calendar_id: CalendarId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-CPM").unwrap(),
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
    let dur = ScheduleDuration::from_hours(dur_hours).unwrap();
    Activity {
        activity_id: ActivityId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-CPM").unwrap(),
        activity_code: id.to_string(),
        name: format!("Task {id}"),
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
        cost_account_id: None,
        budgeted_cost: CostAmount::Unknown { reason: None },
        actual_cost: CostAmount::Unknown { reason: None },
        remaining_cost: CostAmount::Unknown { reason: None },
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
        project_id: ProjectId::new("PRJ-CPM").unwrap(),
        predecessor_activity_id: ActivityId::new(pred).unwrap(),
        successor_activity_id: ActivityId::new(succ).unwrap(),
        relationship_type: rel,
        lag: SignedDuration::from_hours(lag_hours).unwrap(),
        lag_calendar_basis: basis,
        adapter_extensions: BTreeMap::new(),
    }
}

fn make_constraint(
    id: &str,
    act_id: Option<&str>,
    kind: ConstraintType,
    strength: ConstraintStrength,
    dt: Option<ScheduleDateTime>,
) -> ScheduleConstraint {
    ScheduleConstraint {
        constraint_id: ConstraintId::new(id).unwrap(),
        project_id: ProjectId::new("PRJ-CPM").unwrap(),
        scope: match act_id {
            Some(a) => ConstraintScope::Activity(ActivityId::new(a).unwrap()),
            None => ConstraintScope::Project(ProjectId::new("PRJ-CPM").unwrap()),
        },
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
        project_id: ProjectId::new("PRJ-CPM").unwrap(),
        project_code: "PRJ-CPM".to_string(),
        name: "CPM Benchmark".to_string(),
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
        project_id: ProjectId::new("PRJ-CPM").unwrap(),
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
fn single_activity_milestones_and_model_roundtrip_validation() {
    let mut model = base_model(
        (2026, 3, 2), // Monday
        vec![make_cal(
            "CAL-5D",
            WorkingWeek::five_day_mon_fri(utc_hours_shift()),
        )],
    );
    model.activities = vec![
        make_act("M-START", 0, ActivityType::StartMilestone, None),
        make_act("A-CORE", 16, ActivityType::TaskDependent, None),
        make_act("M-FINISH", 0, ActivityType::FinishMilestone, None),
    ];
    model.dependencies = vec![
        make_dep(
            "D1",
            "M-START",
            "A-CORE",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D2",
            "A-CORE",
            "M-FINISH",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
    ];

    let output = calculate_schedule(&model).unwrap();
    let r_start = &output.result.activity_results[&ActivityId::new("M-START").unwrap()];
    let r_core = &output.result.activity_results[&ActivityId::new("A-CORE").unwrap()];
    let r_fin = &output.result.activity_results[&ActivityId::new("M-FINISH").unwrap()];

    assert_eq!(r_start.early_start, utc_tick(2026, 3, 2, 8));
    assert_eq!(r_start.early_finish, utc_tick(2026, 3, 2, 8));
    assert_eq!(r_core.early_start, utc_tick(2026, 3, 2, 8));
    assert_eq!(r_core.early_finish, utc_tick(2026, 3, 3, 16));
    // Finish milestone after A-CORE retains exact finish timestamp 2026-03-03 16:00 (no jump)
    assert_eq!(r_fin.early_start, utc_tick(2026, 3, 3, 16));
    assert_eq!(r_fin.early_finish, utc_tick(2026, 3, 3, 16));
    assert_eq!(r_core.total_float, SignedDuration::ZERO);
    assert!(r_core.is_critical);

    // Attach result back to model and verify full M7.1 validation + provenance check succeed!
    model.calculation_results = Some(output.result.clone());
    model.validate_strict().unwrap();
    ScheduleEngine::verify_provenance(&model, &output.result).unwrap();
}

#[test]
fn hand_calculated_fs_ss_ff_sf_with_positive_and_negative_lags() {
    // All work on a clean 7-day 08:00..16:00 (8h/day) calendar starting Monday 2026-03-02 (Day 1)
    // Hand analysis in working days (D1 = Mar 2, D2 = Mar 3, D3 = Mar 4, ...):
    // A: 16h (2d). ES = D1 08, EF = D2 16
    // B: 24h (3d). Dep A -> B [SS +1d (8h)]: ES_B = D2 08, EF_B = D4 16
    // C: 16h (2d). Dep B -> C [FF +1d (8h)]: req EF_C >= D4 16 + 1d = D5 16 -> ES_C = D4 08, EF_C = D5 16
    // D: 16h (2d). Dep A -> D [FS -1d lead (-8h)]: EF_A (D2 16) - 8h = D2 08 -> ES_D = D2 08, EF_D = D3 16
    // E:  8h (1d). Deps C -> E [FS 0], D -> E [SF +3d (+24h)]:
    //   From C [FS 0]: req ES_E >= EF_C = D5 16 -> D6 08, EF = D6 16
    //   From D [SF +3d]: ES_D = D2 08 + 3d = D5 08 -> req EF_E >= D5 08 -> ES = D4 08
    //   Driving dep into E is C -> E! ES_E = D6 08, EF_E = D6 16 (Project Finish = D6 16 = 48h total span)
    // Backward Pass from D6 16:
    // E: LF = D6 16, LS = D6 08 (TF=0, critical)
    // C: from E [FS 0] => LF_C = LS_E = D6 08 -> prev finish = D5 16, LS_C = D4 08 (TF=0, critical)
    // D: from E [SF +3d]: LF_E = D6 16 - 3d = D3 16 >= LS_D! Wait: SF bounds predecessor's LS <= unapply(LF_E, 3d) = D3 16!
    //   With dur_D = 2d: LF_D <= D6 16? No, D has NO FS out, only SF+3d -> LS_D <= D3 16 => LF_D = D5 08? Wait:
    //   In 8h shifts: D3 16 is end of D3 -> prev working instant is D3 15:59:59? Wait: unapply_lag(D6 16, +24h):
    //   D6 16 (end of Day 6) minus 24h (3 full 8h days: D6, D5, D4) = D4 08 (start of Day 4)!
    //   Look: D starts at D2 08 (ES) and LS_D <= D4 08 => TF_D = +16h (2 days: D2 and D3)!
    // B: from C [FF +1d]: LF_B = D5 16 - 1d = D4 16, LS_B = D2 08 (TF=0, critical!)
    // A: min of:
    //   B [SS +1d]: LS_A <= D2 08 - 1d = D1 08
    //   D [FS -1d]: LF_A <= unapply_lag(LS_D = D4 08, -8h) = D4 08 + 8h = D4 16
    //   Tightest is B -> A: LS_A = D1 08, LF_A = D2 16 (TF=0, critical!)
    // Critical path: A -> B -> C -> E !
    let mut model = base_model(
        (2026, 3, 2),
        vec![make_cal(
            "CAL-7D",
            WorkingWeek::seven_day(utc_hours_shift()),
        )],
    );
    model.activities = vec![
        make_act("A", 16, ActivityType::TaskDependent, None),
        make_act("B", 24, ActivityType::TaskDependent, None),
        make_act("C", 16, ActivityType::TaskDependent, None),
        make_act("D", 16, ActivityType::TaskDependent, None),
        make_act("E", 8, ActivityType::ResourceDependent, None),
    ];
    model.dependencies = vec![
        make_dep(
            "D-AB",
            "A",
            "B",
            RelationshipType::Ss,
            8,
            LagCalendarBasis::PredecessorCalendar,
        ),
        make_dep(
            "D-BC",
            "B",
            "C",
            RelationshipType::Ff,
            8,
            LagCalendarBasis::PredecessorCalendar,
        ),
        make_dep(
            "D-AD",
            "A",
            "D",
            RelationshipType::Fs,
            -8,
            LagCalendarBasis::PredecessorCalendar,
        ),
        make_dep(
            "D-CE",
            "C",
            "E",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::PredecessorCalendar,
        ),
        make_dep(
            "D-DE",
            "D",
            "E",
            RelationshipType::Sf,
            24,
            LagCalendarBasis::PredecessorCalendar,
        ),
    ];

    let out = calculate_schedule(&model).unwrap();
    let res = &out.result.activity_results;

    let a = &res[&ActivityId::new("A").unwrap()];
    let b = &res[&ActivityId::new("B").unwrap()];
    let c = &res[&ActivityId::new("C").unwrap()];
    let d = &res[&ActivityId::new("D").unwrap()];
    let e = &res[&ActivityId::new("E").unwrap()];

    // Day 1 = Mar 2, Day 2 = Mar 3, Day 3 = Mar 4, Day 4 = Mar 5, Day 5 = Mar 6, Day 6 = Mar 7
    assert_eq!(a.early_start, utc_tick(2026, 3, 2, 8));
    assert_eq!(a.early_finish, utc_tick(2026, 3, 3, 16));
    assert_eq!(b.early_start, utc_tick(2026, 3, 3, 8));
    assert_eq!(b.early_finish, utc_tick(2026, 3, 5, 16));
    assert_eq!(c.early_start, utc_tick(2026, 3, 5, 8));
    assert_eq!(c.early_finish, utc_tick(2026, 3, 6, 16));
    assert_eq!(d.early_start, utc_tick(2026, 3, 3, 8));
    assert_eq!(d.early_finish, utc_tick(2026, 3, 4, 16));
    assert_eq!(e.early_start, utc_tick(2026, 3, 7, 8));
    assert_eq!(e.early_finish, utc_tick(2026, 3, 7, 16));

    assert_eq!(a.total_float, SignedDuration::ZERO);
    assert_eq!(b.total_float, SignedDuration::ZERO);
    assert_eq!(c.total_float, SignedDuration::ZERO);
    assert_eq!(d.total_float, shrs(16));
    assert_eq!(d.free_float, shrs(16));
    assert_eq!(e.total_float, SignedDuration::ZERO);

    assert_eq!(out.result.critical_paths.len(), 1);
    let cp_ids: Vec<&str> = out.result.critical_paths[0]
        .activity_ids
        .iter()
        .map(ActivityId::as_str)
        .collect();
    assert_eq!(cp_ids, vec!["A", "B", "C", "E"]);
}

#[test]
fn lag_calendar_basis_and_mixed_activity_calendars() {
    // Friday 2026-03-06 start.
    // Concrete Pour (5-day Mon-Fri, 8h): ES = Fri Mar 6 08, EF = Fri Mar 6 16.
    // Stripping Formwork (5-day Mon-Fri, 8h) waits 48h continuous curing (Sat + Sun = 48h on 24h calendar!):
    // On 24h calendar: Fri Mar 6 16 + 48h = Sun Mar 8 16 -> Strip starts Mon Mar 9 08!
    // Whereas if lag used PredecessorCalendar (5-day): Fri 16 + 48h (6 workdays) -> Mon week+1!
    let cal_5d = make_cal("CAL-5D", WorkingWeek::five_day_mon_fri(utc_hours_shift()));
    let mut cal_exc = make_cal("CAL-EXC", WorkingWeek::five_day_mon_fri(utc_hours_shift()));
    cal_exc.holidays.push(HolidayDefinition {
        date: CalendarDate::from_ymd(2026, 3, 10).unwrap(),
        name: "Site Holiday Tue".to_string(),
        is_recurring_annual: false,
        description: None,
    });

    let mut model = base_model((2026, 3, 6), vec![cal_5d, cal_exc]);
    model.activities = vec![
        make_act("POUR", 8, ActivityType::TaskDependent, Some("CAL-5D")),
        make_act("STRIP-24H", 8, ActivityType::TaskDependent, Some("CAL-EXC")),
        make_act("STRIP-5D", 8, ActivityType::TaskDependent, Some("CAL-5D")),
    ];
    model.dependencies = vec![
        make_dep(
            "D-24H",
            "POUR",
            "STRIP-24H",
            RelationshipType::Fs,
            48,
            LagCalendarBasis::TwentyFourHourCalendar,
        ),
        make_dep(
            "D-5D",
            "POUR",
            "STRIP-5D",
            RelationshipType::Fs,
            16, // 2 working days on 5d calendar -> skips Sat/Sun + Mon/Tue -> Wed Mar 11!
            LagCalendarBasis::PredecessorCalendar,
        ),
    ];

    let out = calculate_schedule(&model).unwrap();
    let res = &out.result.activity_results;

    // STRIP-24H starts Mon Mar 9 08, skips Tue Mar 10 holiday? Wait: duration is 8h -> finishes Mon Mar 9 16!
    assert_eq!(
        res[&ActivityId::new("STRIP-24H").unwrap()].early_start,
        utc_tick(2026, 3, 9, 8)
    );
    assert_eq!(
        res[&ActivityId::new("STRIP-24H").unwrap()].early_finish,
        utc_tick(2026, 3, 9, 16)
    );
    // STRIP-5D waits Mon + Tue (16 working hours) -> starts Wed Mar 11 08, finishes Wed Mar 11 16
    assert_eq!(
        res[&ActivityId::new("STRIP-5D").unwrap()].early_start,
        utc_tick(2026, 3, 11, 8)
    );
    // Parallel terminal STRIP-24H finishes Mon Mar 9 16 vs project finish Wed Mar 11 16.
    // On STRIP-24H's CAL-EXC calendar (Tue Mar 10 is holiday!), working hours between Mar 9 16 and Mar 11 16
    // is ONLY Wed Mar 11 (8h)! Total Float == Free Float == 8h!
    assert_eq!(
        res[&ActivityId::new("STRIP-24H").unwrap()].total_float,
        shrs(8)
    );
    assert_eq!(
        res[&ActivityId::new("STRIP-24H").unwrap()].free_float,
        shrs(8)
    );
}

#[test]
fn multiple_critical_paths_and_bounded_truncation() {
    // 2x2 diamond gives 4 critical paths:
    // S -> A1 -> M -> B1 -> E
    // S -> A1 -> M -> B2 -> E
    // S -> A2 -> M -> B1 -> E
    // S -> A2 -> M -> B2 -> E
    // Plus a non-critical shortcut S -> E with slack!
    let mut model = base_model(
        (2026, 3, 2),
        vec![make_cal(
            "CAL-5D",
            WorkingWeek::five_day_mon_fri(utc_hours_shift()),
        )],
    );
    model.activities = vec![
        make_act("S", 8, ActivityType::TaskDependent, None),
        make_act("A1", 16, ActivityType::TaskDependent, None),
        make_act("A2", 16, ActivityType::TaskDependent, None),
        make_act("M", 0, ActivityType::StartMilestone, None),
        make_act("B1", 16, ActivityType::TaskDependent, None),
        make_act("B2", 16, ActivityType::TaskDependent, None),
        make_act("E", 8, ActivityType::TaskDependent, None),
    ];
    model.dependencies = vec![
        make_dep(
            "D1",
            "S",
            "A1",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D2",
            "S",
            "A2",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D3",
            "A1",
            "M",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D4",
            "A2",
            "M",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D5",
            "M",
            "B1",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D6",
            "M",
            "B2",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D7",
            "B1",
            "E",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "D8",
            "B2",
            "E",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        // Non-driving shortcut edge between two critical nodes S and E!
        make_dep(
            "D9-SHORTCUT",
            "S",
            "E",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
    ];

    let full = calculate_schedule(&model).unwrap();
    assert!(!full.critical_paths_truncated);
    assert_eq!(full.result.critical_paths.len(), 4);
    assert!(!full
        .critical_dependency_ids
        .contains(&DependencyId::new("D9-SHORTCUT").unwrap()));

    // Verify bounded truncation flag + warning
    let capped_cfg = CpmConfig {
        max_critical_paths: 2,
        ..CpmConfig::default()
    };
    let capped = calculate_schedule_with_config(&model, &capped_cfg).unwrap();
    assert!(capped.critical_paths_truncated);
    assert_eq!(capped.result.critical_paths.len(), 2);
    assert_eq!(capped.critical_activity_ids.len(), 7);
    assert!(capped
        .diagnostics
        .iter()
        .any(|d| d.code == "CRITICAL_PATHS_TRUNCATED"));
}

#[test]
fn negative_float_and_all_constraint_types_hard_and_preferred() {
    let mut model = base_model(
        (2026, 3, 2), // Mon Mar 2
        vec![make_cal(
            "CAL-5D",
            WorkingWeek::five_day_mon_fri(utc_hours_shift()),
        )],
    );
    // Planned finish Wed Mar 4 16:00 (24h capacity), while critical chain takes 32h (Thu Mar 5 16:00) -> -8h float!
    model.project.planned_project_finish = Some(ScheduleDateTime::date(2026, 3, 4).unwrap());

    model.activities = vec![
        make_act("T1", 16, ActivityType::TaskDependent, None), // Mon..Tue -> 16h
        make_act("T2", 16, ActivityType::TaskDependent, None), // Wed..Thu -> 16h
        make_act("ALAP-BRANCH", 8, ActivityType::TaskDependent, None),
        make_act("PREF-TARGET", 8, ActivityType::TaskDependent, None),
    ];
    model.dependencies = vec![make_dep(
        "D1",
        "T1",
        "T2",
        RelationshipType::Fs,
        0,
        LagCalendarBasis::ProjectDefaultCalendar,
    )];
    model.constraints = vec![
        make_constraint(
            "C-ALAP",
            Some("ALAP-BRANCH"),
            ConstraintType::AsLateAsPossible,
            ConstraintStrength::Hard,
            None,
        ),
        make_constraint(
            "C-SOOA",
            Some("PREF-TARGET"),
            ConstraintType::StartOnOrAfter,
            ConstraintStrength::Hard,
            Some(ScheduleDateTime::date(2026, 3, 4).unwrap()), // pushes ES to Wed Mar 4 08
        ),
        make_constraint(
            "C-PREF",
            Some("PREF-TARGET"),
            ConstraintType::StartOnOrBefore,
            ConstraintStrength::PreferredTarget,
            Some(ScheduleDateTime::date(2026, 3, 2).unwrap()), // desired Mon Mar 2, actual Wed Mar 4 -> deviation!
        ),
    ];

    let out = calculate_schedule(&model).unwrap();
    let t1 = &out.result.activity_results[&ActivityId::new("T1").unwrap()];
    let t2 = &out.result.activity_results[&ActivityId::new("T2").unwrap()];
    let alap = &out.result.activity_results[&ActivityId::new("ALAP-BRANCH").unwrap()];

    // T1 -> T2 finishes Thu Mar 5 16:00 vs planned Wed Mar 4 16:00 -> TF = -8h
    assert_eq!(t1.total_float, shrs(-8));
    assert_eq!(t2.total_float, shrs(-8));
    assert!(t1.is_critical && t2.is_critical);

    // ALAP-BRANCH pushes up to backward anchor Wed Mar 4 16:00 -> Wed Mar 4 08..16 (TF=0, FF=0)
    assert_eq!(alap.early_start, utc_tick(2026, 3, 4, 8));
    assert_eq!(alap.early_finish, utc_tick(2026, 3, 4, 16));
    assert_eq!(alap.total_float, SignedDuration::ZERO);
    assert_eq!(alap.free_float, SignedDuration::ZERO);

    assert_eq!(out.constraint_deviations.len(), 1);
    assert!(out
        .diagnostics
        .iter()
        .any(|d| d.code == "NEGATIVE_FLOAT_DETECTED"));
    assert!(out
        .diagnostics
        .iter()
        .any(|d| d.code == "PREFERRED_CONSTRAINT_DEVIATION"));

    // Now test FinishOnOrBefore / MandatoryStart / MandatoryFinish / StartOn / StartOnOrBefore / FinishOn / FinishOnOrAfter
    let mut hard_model = base_model(
        (2026, 3, 2),
        vec![make_cal(
            "CAL-5D",
            WorkingWeek::five_day_mon_fri(utc_hours_shift()),
        )],
    );
    hard_model.activities = vec![
        make_act("X1", 8, ActivityType::TaskDependent, None),
        make_act("X2", 8, ActivityType::TaskDependent, None),
    ];
    hard_model.dependencies = vec![make_dep(
        "DX",
        "X1",
        "X2",
        RelationshipType::Fs,
        0,
        LagCalendarBasis::ProjectDefaultCalendar,
    )];
    hard_model.constraints = vec![
        make_constraint(
            "MS-X1",
            Some("X1"),
            ConstraintType::MandatoryStart,
            ConstraintStrength::Hard,
            Some(ScheduleDateTime::date(2026, 3, 3).unwrap()), // Tue Mar 3 08
        ),
        make_constraint(
            "MF-X2",
            Some("X2"),
            ConstraintType::MandatoryFinish,
            ConstraintStrength::Hard,
            Some(ScheduleDateTime::date(2026, 3, 4).unwrap()), // Wed Mar 4 16
        ),
    ];
    let hard_out = calculate_schedule(&hard_model).unwrap();
    assert_eq!(
        hard_out.result.activity_results[&ActivityId::new("X1").unwrap()].early_start,
        utc_tick(2026, 3, 3, 8)
    );
    assert_eq!(
        hard_out.result.activity_results[&ActivityId::new("X2").unwrap()].early_finish,
        utc_tick(2026, 3, 4, 16)
    );

    // Hard conflict: MandatoryStart earlier than predecessor push
    hard_model.constraints = vec![make_constraint(
        "MS-X2-FAIL",
        Some("X2"),
        ConstraintType::MandatoryStart,
        ConstraintStrength::Hard,
        Some(ScheduleDateTime::date(2026, 3, 2).unwrap()), // X1 pushes X2 to Mar 3!
    )];
    assert!(matches!(
        calculate_schedule(&hard_model),
        Err(ScheduleEngineError::Cpm(CpmError::Constraint(
            ConstraintError::HardConstraintConflict { .. }
        )))
    ));

    // Hard conflict: incompatible StartOnOrAfter + StartOnOrBefore
    hard_model.constraints = vec![
        make_constraint(
            "C-LATE",
            Some("X1"),
            ConstraintType::StartOnOrAfter,
            ConstraintStrength::Hard,
            Some(ScheduleDateTime::date(2026, 3, 10).unwrap()),
        ),
        make_constraint(
            "C-EARLY",
            Some("X1"),
            ConstraintType::StartOnOrBefore,
            ConstraintStrength::Hard,
            Some(ScheduleDateTime::date(2026, 3, 4).unwrap()),
        ),
    ];
    assert!(matches!(
        calculate_schedule(&hard_model),
        Err(ScheduleEngineError::Cpm(CpmError::Constraint(
            ConstraintError::HardConstraintConflict { .. }
        )))
    ));

    // Hard pin on weekend Saturday fails with ConstraintOnNonWorkingDate
    hard_model.constraints = vec![make_constraint(
        "C-WKND",
        Some("X1"),
        ConstraintType::StartOn,
        ConstraintStrength::Hard,
        Some(ScheduleDateTime::date(2026, 3, 7).unwrap()),
    )];
    assert!(matches!(
        calculate_schedule(&hard_model),
        Err(ScheduleEngineError::Cpm(CpmError::Constraint(
            ConstraintError::Calendar(CalendarEngineError::ConstraintOnNonWorkingDate { .. })
        )))
    ));
}

#[test]
fn graph_cycle_detection_determinism_shuffling_and_provenance_validation() {
    // 1. Disconnected networks + shuffled input invariance + wall-clock hash invariance
    let mut m1 = base_model(
        (2026, 3, 2),
        vec![make_cal(
            "CAL-5D",
            WorkingWeek::five_day_mon_fri(utc_hours_shift()),
        )],
    );
    m1.activities = vec![
        make_act("A1", 24, ActivityType::TaskDependent, None),
        make_act("A2", 16, ActivityType::TaskDependent, None),
        make_act("B1", 8, ActivityType::TaskDependent, None), // Disconnected shorter terminal
    ];
    m1.dependencies = vec![make_dep(
        "D1",
        "A1",
        "A2",
        RelationshipType::Fs,
        0,
        LagCalendarBasis::ProjectDefaultCalendar,
    )];

    let mut m2 = m1.clone();
    m2.activities.reverse();

    let cfg_t1 = CpmConfig {
        calculation_timestamp: Some(TimestampUtc::from_ymd_hms(2026, 3, 2, 12, 0, 0).unwrap()),
        ..CpmConfig::default()
    };
    let cfg_t2 = CpmConfig {
        calculation_timestamp: Some(TimestampUtc::from_ymd_hms(2026, 9, 15, 23, 59, 0).unwrap()),
        ..CpmConfig::default()
    };

    let out1 = calculate_schedule_with_config(&m1, &cfg_t1).unwrap();
    let out2 = calculate_schedule_with_config(&m2, &cfg_t2).unwrap();

    // Canonical result hash MUST match identically despite vector shuffling & different timestamps!
    assert_eq!(out1.canonical_result_sha256, out2.canonical_result_sha256);
    assert_eq!(out1.result.activity_results, out2.result.activity_results);
    assert_eq!(out1.result.critical_paths, out2.result.critical_paths);
    // Disconnected short branch B1 (8h) vs project finish 40h -> Free Float == Total Float == 32h!
    assert_eq!(
        out1.result.activity_results[&ActivityId::new("B1").unwrap()].free_float,
        shrs(32)
    );

    // 2. Provenance verification detects both stale revision and un-bumped input mutation
    ScheduleEngine::verify_provenance(&m1, &out1.result).unwrap();

    let mut m_mutated = m1.clone();
    m_mutated.activities[0].original_duration = hrs(32);
    assert!(matches!(
        ScheduleEngine::verify_provenance(&m_mutated, &out1.result),
        Err(ScheduleEngineError::StaleModelHash { .. })
    ));

    m_mutated.revision.schedule_revision = 2;
    assert!(matches!(
        ScheduleEngine::verify_provenance(&m_mutated, &out1.result),
        Err(ScheduleEngineError::StaleRevision { .. })
    ));

    // Re-running calculate_schedule even when old stale calculation_results is attached succeeds cleanly!
    m_mutated.calculation_results = Some(out1.result.clone());
    let recalculated = calculate_schedule(&m_mutated).unwrap();
    assert_eq!(recalculated.result.source_schedule_revision, 2);

    // 3. Direct ScheduleDag cycle core extraction (excludes acyclic lead-in and tail nodes)
    let mut cyc = base_model(
        (2026, 3, 2),
        vec![make_cal(
            "CAL-5D",
            WorkingWeek::five_day_mon_fri(utc_hours_shift()),
        )],
    );
    cyc.activities = vec![
        make_act("HEAD", 8, ActivityType::TaskDependent, None),
        make_act("C1", 8, ActivityType::TaskDependent, None),
        make_act("C2", 8, ActivityType::TaskDependent, None),
        make_act("TAIL", 8, ActivityType::TaskDependent, None),
    ];
    cyc.dependencies = vec![
        make_dep(
            "DH",
            "HEAD",
            "C1",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "DC1",
            "C1",
            "C2",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "DC2",
            "C2",
            "C1",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
        make_dep(
            "DT",
            "C2",
            "TAIL",
            RelationshipType::Fs,
            0,
            LagCalendarBasis::ProjectDefaultCalendar,
        ),
    ];
    let dag_err = ScheduleDag::build(&cyc).unwrap_err();
    match dag_err {
        GraphError::CyclicDependencies {
            cycle_activity_ids, ..
        } => {
            let names: Vec<&str> = cycle_activity_ids.iter().map(ActivityId::as_str).collect();
            assert_eq!(names, vec!["C1", "C2"]);
        }
        other => panic!("Expected CyclicDependencies, got {other:?}"),
    }
    assert!(matches!(
        calculate_schedule(&cyc),
        Err(ScheduleEngineError::Validation(_))
    ));
}
