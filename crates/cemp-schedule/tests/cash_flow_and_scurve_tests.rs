//! Comprehensive offline integration tests for M7.3 time-phased cash flows,
//! S-curves, multi-level aggregations, multi-currency FX consolidation, provenance,
//! stale-CPM rejection, and canonical determinism.

use cemp_schedule::{
    calculate_schedule, Activity, ActivityId, ActivityStatus, ActivityType,
    ActualRateAssumptionPolicy, Calendar, CalendarDate, CalendarId, CalendarType, CashFlowConfig,
    CashFlowGranularity, CashFlowScenario, ConstraintId, ConstraintScope, ConstraintStrength,
    ConstraintType, CostAccount, CostAccountId, CostAmount, CostCompositionPolicy, CostEngine,
    CostEngineConfig, CostEngineError, CurrencyCode, Dependency, DependencyId, ExactDecimal,
    ExchangeRateRecord, FxConfig, HolidayDefinition, LagCalendarBasis, Money, PercentComplete,
    PercentCompleteType, Project, ProjectId, RelationshipType, Resource, ResourceAssignment,
    ResourceAssignmentId, ResourceId, ResourceType, ResourceUnit, RoundingMode,
    ScheduleAuthorityStatus, ScheduleConstraint, ScheduleDateTime, ScheduleDuration,
    ScheduleEngineError, ScheduleMode, ScheduleModel, SignedDuration, TimeOfDay, TimeZoneId,
    TimestampUtc, WbsElement, WbsId, WorkingInterval, WorkingWeek,
};
use chrono::NaiveDate;
use std::collections::BTreeMap;

fn dec(s: &str) -> ExactDecimal {
    ExactDecimal::parse(s).unwrap()
}

fn usd_code() -> CurrencyCode {
    CurrencyCode::new("USD").unwrap()
}

fn eur_code() -> CurrencyCode {
    CurrencyCode::new("EUR").unwrap()
}

fn usd(s: &str) -> Money {
    Money::new(dec(s), usd_code())
}

fn eur(s: &str) -> Money {
    Money::new(dec(s), eur_code())
}

fn utc_dt(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> ScheduleDateTime {
    ScheduleDateTime::local(y, m, d, hh, mm, 0, Some(TimeZoneId::utc())).unwrap()
}

fn make_standard_calendar(proj_id: &ProjectId, cal_id: &str, days: u8) -> Calendar {
    let shift = vec![
        WorkingInterval::new(TimeOfDay::hm(8, 0).unwrap(), TimeOfDay::hm(12, 0).unwrap()),
        WorkingInterval::new(TimeOfDay::hm(13, 0).unwrap(), TimeOfDay::hm(17, 0).unwrap()),
    ];
    let week = match days {
        5 => WorkingWeek::five_day_mon_fri(shift),
        6 => WorkingWeek::six_day_mon_sat(shift),
        7 => WorkingWeek::seven_day(shift),
        _ => panic!("unsupported"),
    };
    Calendar {
        calendar_id: CalendarId::new(cal_id).unwrap(),
        project_id: proj_id.clone(),
        name: format!("{days}-Day Split-Shift Calendar"),
        calendar_type: CalendarType::Project,
        time_zone: TimeZoneId::utc(),
        default_working_week: week,
        holidays: Vec::new(),
        exceptions: Vec::new(),
        adapter_extensions: BTreeMap::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn make_activity(
    proj_id: &ProjectId,
    id: &str,
    wbs_id: Option<&str>,
    cal_id: Option<&str>,
    ca_id: Option<&str>,
    dur_hours: i64,
    budgeted: CostAmount,
    actual: CostAmount,
    remaining: CostAmount,
) -> Activity {
    let dur = ScheduleDuration::from_hours(dur_hours).unwrap();
    Activity {
        activity_id: ActivityId::new(id).unwrap(),
        project_id: proj_id.clone(),
        activity_code: id.to_string(),
        name: format!("Task {id}"),
        description: None,
        wbs_id: wbs_id.map(|w| WbsId::new(w).unwrap()),
        activity_type: if dur_hours == 0 {
            ActivityType::StartMilestone
        } else {
            ActivityType::TaskDependent
        },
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
        cost_account_id: ca_id.map(|c| CostAccountId::new(c).unwrap()),
        budgeted_cost: budgeted,
        actual_cost: actual,
        remaining_cost: remaining,
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: BTreeMap::new(),
    }
}

#[test]
fn cash_flow_daily_weekly_monthly_calendars_milestones_and_early_vs_late_scurve() {
    let proj_id = ProjectId::new("PRJ-CF").unwrap();
    // Monday 2026-03-30 08:00 UTC -> spans March + April across week boundary and holiday on Wed 2026-04-01
    let mut project = Project {
        project_id: proj_id.clone(),
        project_code: "CF-1".to_string(),
        name: "Cross-Month Multi-Calendar Cash Flow".to_string(),
        description: None,
        project_start: Some(utc_dt(2026, 3, 30, 8, 0)),
        planned_project_finish: None,
        data_date: Some(utc_dt(2026, 3, 30, 8, 0)),
        default_calendar_id: Some(CalendarId::new("CAL-5D").unwrap()),
        base_currency: usd_code(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let mut cal_5d = make_standard_calendar(&proj_id, "CAL-5D", 5);
    cal_5d.holidays.push(HolidayDefinition {
        date: CalendarDate::from_ymd(2026, 4, 1).unwrap(),
        name: "April Fools Maintenance Holiday".to_string(),
        is_recurring_annual: false,
        description: None,
    });
    let cal_7d = make_standard_calendar(&proj_id, "CAL-7D", 7);

    project.planned_project_finish = Some(utc_dt(2026, 4, 6, 17, 0));

    let m0 = make_activity(
        &proj_id,
        "M0",
        Some("WBS-SUB"),
        None,
        Some("CA-MAIN"),
        0,
        CostAmount::Known(usd("100")),
        CostAmount::Known(usd("0")),
        CostAmount::Known(usd("100")),
    );
    let a_crit = make_activity(
        &proj_id,
        "A-CRIT",
        Some("WBS-SUB"),
        Some("CAL-5D"),
        Some("CA-MAIN"),
        40,
        CostAmount::Known(usd("500")),
        CostAmount::Known(usd("0")),
        CostAmount::Known(usd("500")),
    );
    let a_float = make_activity(
        &proj_id,
        "A-FLOAT",
        Some("WBS-ROOT"),
        Some("CAL-7D"),
        Some("CA-MAIN"),
        16,
        CostAmount::Known(usd("200")),
        CostAmount::Known(usd("0")),
        CostAmount::Known(usd("200")),
    );

    let mut model = ScheduleModel::new(project);
    model.calendars = vec![cal_5d, cal_7d];
    model.wbs = vec![
        WbsElement {
            wbs_id: WbsId::new("WBS-ROOT").unwrap(),
            project_id: proj_id.clone(),
            wbs_code: "1".to_string(),
            name: "Project WBS".to_string(),
            parent_wbs_id: None,
            display_order: 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        WbsElement {
            wbs_id: WbsId::new("WBS-SUB").unwrap(),
            project_id: proj_id.clone(),
            wbs_code: "1.1".to_string(),
            name: "Sub WBS".to_string(),
            parent_wbs_id: Some(WbsId::new("WBS-ROOT").unwrap()),
            display_order: 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    model.cost_accounts = vec![CostAccount {
        cost_account_id: CostAccountId::new("CA-MAIN").unwrap(),
        project_id: proj_id.clone(),
        account_code: "0100".to_string(),
        name: "Main Works".to_string(),
        parent_cost_account_id: None,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    model.activities = vec![m0, a_crit, a_float];
    model.dependencies = vec![
        Dependency {
            dependency_id: DependencyId::new("D1").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: ActivityId::new("M0").unwrap(),
            successor_activity_id: ActivityId::new("A-CRIT").unwrap(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("D2").unwrap(),
            project_id: proj_id,
            predecessor_activity_id: ActivityId::new("M0").unwrap(),
            successor_activity_id: ActivityId::new("A-FLOAT").unwrap(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    // 1. Daily granularity check: April 1 (holiday on CAL-5D) gets 0 spend!
    let daily_cfg = CostEngineConfig {
        cash_flow: CashFlowConfig {
            granularity: CashFlowGranularity::Daily,
            allocation_scale: 2,
            rounding: RoundingMode::HalfUp,
        },
        ..Default::default()
    };
    let daily_out = CostEngine::calculate_with_config(&model, &daily_cfg).unwrap();
    let cf_daily = &daily_out.result.cash_flow;

    assert!(cf_daily
        .diagnostics
        .zero_duration_event_activities
        .contains(&ActivityId::new("M0").unwrap()));

    assert_eq!(
        cf_daily.scenario_reconciliation_totals[&CashFlowScenario::PlannedEarly][&usd_code()],
        dec("800")
    );
    assert_eq!(
        cf_daily.scenario_reconciliation_totals[&CashFlowScenario::PlannedLate][&usd_code()],
        dec("800")
    );

    let apr1 = CalendarDate(NaiveDate::from_ymd_opt(2026, 4, 1).unwrap());
    if let Some(entry_apr1) = cf_daily.period_series[&CashFlowScenario::PlannedEarly]
        .iter()
        .find(|p| p.period.start_date == apr1)
    {
        assert_eq!(
            entry_apr1
                .amounts_by_currency
                .get(&usd_code())
                .copied()
                .unwrap_or(ExactDecimal::ZERO),
            ExactDecimal::ZERO
        );
    }

    // Early vs Late divergence in March (Mar 30 + Mar 31)
    let mar30 = CalendarDate(NaiveDate::from_ymd_opt(2026, 3, 30).unwrap());
    let mar31 = CalendarDate(NaiveDate::from_ymd_opt(2026, 3, 31).unwrap());
    let early_mar_sum: ExactDecimal = cf_daily.period_series[&CashFlowScenario::PlannedEarly]
        .iter()
        .filter(|p| p.period.start_date == mar30 || p.period.start_date == mar31)
        .map(|p| {
            p.amounts_by_currency
                .get(&usd_code())
                .copied()
                .unwrap_or(ExactDecimal::ZERO)
        })
        .fold(ExactDecimal::ZERO, |acc, x| acc.checked_add(x).unwrap());
    let late_mar_sum: ExactDecimal = cf_daily.period_series[&CashFlowScenario::PlannedLate]
        .iter()
        .filter(|p| p.period.start_date == mar30 || p.period.start_date == mar31)
        .map(|p| {
            p.amounts_by_currency
                .get(&usd_code())
                .copied()
                .unwrap_or(ExactDecimal::ZERO)
        })
        .fold(ExactDecimal::ZERO, |acc, x| acc.checked_add(x).unwrap());
    assert_eq!(early_mar_sum, dec("500"));
    assert_eq!(late_mar_sum, dec("300"));

    // 2. Weekly ISO Monday granularity check (Week 1: Mon Mar 30..Sun Apr 5; Week 2: Mon Apr 6..Sun Apr 12)
    let mut weekly_cfg = CostEngineConfig::default();
    weekly_cfg.cash_flow.granularity = CashFlowGranularity::WeeklyIsoMonday;
    let weekly_out = CostEngine::calculate_with_config(&model, &weekly_cfg).unwrap();
    let cf_weekly = &weekly_out.result.cash_flow;
    assert_eq!(cf_weekly.timeline.len(), 2);
    assert_eq!(
        cf_weekly.timeline[0].start_date,
        CalendarDate(NaiveDate::from_ymd_opt(2026, 3, 30).unwrap())
    );
    assert_eq!(
        cf_weekly.timeline[0].end_date_exclusive,
        CalendarDate(NaiveDate::from_ymd_opt(2026, 4, 6).unwrap())
    );
    assert_eq!(
        cf_weekly.scenario_reconciliation_totals[&CashFlowScenario::PlannedEarly][&usd_code()],
        dec("800")
    );

    // 3. Monthly granularity check + S-curve monotonicity + exact S-curve terminal equality
    let monthly_out = CostEngine::calculate(&model).unwrap();
    let cf_monthly = &monthly_out.result.cash_flow;
    assert_eq!(cf_monthly.timeline.len(), 2);
    assert_eq!(cf_monthly.timeline[0].period_id, "2026-03");
    assert_eq!(cf_monthly.timeline[1].period_id, "2026-04");

    let s_early = &cf_monthly.s_curves[&CashFlowScenario::PlannedEarly];
    assert_eq!(
        s_early[0].cumulative_amounts_by_currency[&usd_code()],
        dec("500")
    );
    assert_eq!(
        s_early[1].cumulative_amounts_by_currency[&usd_code()],
        dec("800")
    );
    assert!(s_early[1].is_complete);
    let s_late = &cf_monthly.s_curves[&CashFlowScenario::PlannedLate];
    assert_eq!(
        s_late[0].cumulative_amounts_by_currency[&usd_code()],
        dec("300")
    );
    assert_eq!(
        s_late[1].cumulative_amounts_by_currency[&usd_code()],
        dec("800")
    );

    assert_eq!(model.authority_status, ScheduleAuthorityStatus::Draft);
}

#[test]
fn actual_remaining_scurves_cross_year_unknowns_rollups_fx_and_variances() {
    let proj_id = ProjectId::new("PRJ-MIX").unwrap();
    let project = Project {
        project_id: proj_id.clone(),
        project_code: "MIX-2026".to_string(),
        name: "Cross-Year Multi-Currency Rollup".to_string(),
        description: None,
        project_start: Some(utc_dt(2026, 12, 28, 8, 0)),
        planned_project_finish: None,
        data_date: Some(utc_dt(2027, 1, 1, 8, 0)),
        default_calendar_id: Some(CalendarId::new("CAL-7D").unwrap()),
        base_currency: usd_code(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let cal = make_standard_calendar(&proj_id, "CAL-7D", 7);

    let mut act1 = make_activity(
        &proj_id,
        "ACT-1",
        Some("WBS-CIVIL"),
        None,
        Some("CA-STR"),
        48,
        CostAmount::Known(usd("1000")),
        CostAmount::Known(usd("600")),
        CostAmount::Known(usd("500")),
    );
    act1.status = ActivityStatus::InProgress;
    act1.actual_start = Some(utc_dt(2026, 12, 28, 8, 0));
    act1.actual_finish = Some(utc_dt(2026, 12, 31, 17, 0));
    act1.actual_duration = Some(ScheduleDuration::from_hours(32).unwrap());
    act1.remaining_duration = Some(ScheduleDuration::from_hours(16).unwrap());
    act1.percent_complete = Some(PercentComplete::from_integer(66));

    let act2 = make_activity(
        &proj_id,
        "ACT-2",
        Some("WBS-ROOT"),
        None,
        Some("CA-MAT"),
        24,
        CostAmount::Known(eur("200")),
        CostAmount::Known(eur("0")),
        CostAmount::Known(eur("200")),
    );

    let act3 = make_activity(
        &proj_id,
        "ACT-3",
        None,
        None,
        None,
        8,
        CostAmount::Known(usd("300")),
        CostAmount::Known(usd("100")),
        CostAmount::Unknown {
            reason: Some("Pending subcontractor quote".to_string()),
        },
    );

    let mut model = ScheduleModel::new(project);
    model.calendars = vec![cal];
    model.wbs = vec![
        WbsElement {
            wbs_id: WbsId::new("WBS-ROOT").unwrap(),
            project_id: proj_id.clone(),
            wbs_code: "1".to_string(),
            name: "Root".to_string(),
            parent_wbs_id: None,
            display_order: 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        WbsElement {
            wbs_id: WbsId::new("WBS-CIVIL").unwrap(),
            project_id: proj_id.clone(),
            wbs_code: "1.1".to_string(),
            name: "Civil Sub".to_string(),
            parent_wbs_id: Some(WbsId::new("WBS-ROOT").unwrap()),
            display_order: 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    model.cost_accounts = vec![
        CostAccount {
            cost_account_id: CostAccountId::new("CA-STR").unwrap(),
            project_id: proj_id.clone(),
            account_code: "100".to_string(),
            name: "Structural".to_string(),
            parent_cost_account_id: None,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        CostAccount {
            cost_account_id: CostAccountId::new("CA-MAT").unwrap(),
            project_id: proj_id.clone(),
            account_code: "200".to_string(),
            name: "Materials".to_string(),
            parent_cost_account_id: None,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    model.exchange_rates = vec![ExchangeRateRecord {
        source_currency: eur_code(),
        target_currency: usd_code(),
        rate: dec("1.20"),
        effective_date: CalendarDate::from_ymd(2026, 12, 15).unwrap(),
        rate_source: "ECB".to_string(),
        reference_id: None,
        recorded_at: Some(TimestampUtc::from_ymd_hms(2026, 12, 15, 9, 0, 0).unwrap()),
    }];
    model.activities = vec![act1, act2, act3];

    let cfg = CostEngineConfig {
        actual_rate_policy: ActualRateAssumptionPolicy::AllowStaticResourceRateWithAudit,
        composition_policy: CostCompositionPolicy::ResourceDetailTakesPrecedence,
        fx: Some(FxConfig {
            target_scale: 2,
            rounding: RoundingMode::HalfUp,
            allow_inverse: false,
            as_of_date: Some(CalendarDate::from_ymd(2027, 1, 5).unwrap()),
            source_priority: vec!["ECB".to_string()],
        }),
        cash_flow: CashFlowConfig {
            granularity: CashFlowGranularity::Monthly,
            allocation_scale: 2,
            rounding: RoundingMode::HalfUp,
        },
        cpm: Default::default(),
        calculated_at: None,
    };

    let out = CostEngine::calculate_with_config(&model, &cfg).unwrap();
    let agg = &out.result.aggregation;

    assert_eq!(agg.by_currency[&usd_code()].planned, dec("1300"));
    assert_eq!(agg.by_currency[&eur_code()].planned, dec("200"));
    assert!(agg.project_totals.planned.is_complete);
    assert!(!agg.project_totals.remaining.is_complete);
    assert_eq!(agg.project_totals.remaining.unknown_item_count, 1);

    let fx_cons = agg.base_currency_consolidation.as_ref().unwrap();
    assert_eq!(fx_cons.base_currency, usd_code());
    assert_eq!(fx_cons.planned.known_subtotal, dec("1540.00"));
    assert_eq!(fx_cons.actual.known_subtotal, dec("700.00"));
    assert!(!fx_cons.remaining.is_complete);

    let wbs_civil = &agg.wbs_rollups[&WbsId::new("WBS-CIVIL").unwrap()];
    assert_eq!(
        wbs_civil.rolled_up_totals.budget_vs_actual_variance[&usd_code()],
        dec("400")
    );
    assert_eq!(
        wbs_civil.rolled_up_totals.budget_vs_forecast_variance[&usd_code()],
        dec("-100")
    );
    assert_eq!(
        wbs_civil.rolled_up_totals.remaining_vs_budget_balance[&usd_code()],
        dec("500")
    );

    let wbs_root = &agg.wbs_rollups[&WbsId::new("WBS-ROOT").unwrap()];
    assert_eq!(
        wbs_root.rolled_up_totals.planned.known_totals_by_currency[&usd_code()],
        dec("1000")
    );
    assert_eq!(
        wbs_root.rolled_up_totals.planned.known_totals_by_currency[&eur_code()],
        dec("200")
    );
    assert!(agg.reconciliation.project_matches_wbs_rollup);

    let cf = &out.result.cash_flow;
    assert_eq!(cf.timeline[0].period_id, "2026-12");
    assert_eq!(cf.timeline[1].period_id, "2027-01");
    assert!(cf
        .diagnostics
        .unknown_cost_activities
        .contains(&ActivityId::new("ACT-3").unwrap()));
    assert!(cf
        .diagnostics
        .incomplete_actual_activities
        .contains(&ActivityId::new("ACT-3").unwrap()));
    assert!(!cf.period_series[&CashFlowScenario::Actual][0].is_complete);
    assert!(!cf.period_series[&CashFlowScenario::RemainingForecast][0].is_complete);
    assert!(!cf.period_series[&CashFlowScenario::ActualPlusRemaining][0].is_complete);

    // RemainingForecast sits entirely at/after data_date (2027-01), never before data_date!
    let rem_2027_jan = cf.period_series[&CashFlowScenario::RemainingForecast]
        .iter()
        .find(|p| p.period.period_id == "2027-01")
        .expect("2027-01 remaining entry present");
    assert_eq!(rem_2027_jan.amounts_by_currency[&usd_code()], dec("500"));
    assert_eq!(rem_2027_jan.amounts_by_currency[&eur_code()], dec("200"));
}

#[test]
fn stale_cpm_rejection_provenance_verification_and_shuffled_input_sha256_invariance() {
    let proj_id = ProjectId::new("PRJ-DET").unwrap();
    let project = Project {
        project_id: proj_id.clone(),
        project_code: "DET".to_string(),
        name: "Determinism & Stale Detection".to_string(),
        description: None,
        project_start: Some(utc_dt(2026, 5, 4, 8, 0)),
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: Some(CalendarId::new("CAL-5D").unwrap()),
        base_currency: usd_code(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let cal = make_standard_calendar(&proj_id, "CAL-5D", 5);
    let mut model = ScheduleModel::new(project);
    model.calendars = vec![cal];
    model.wbs = vec![
        WbsElement {
            wbs_id: WbsId::new("WBS-A").unwrap(),
            project_id: proj_id.clone(),
            wbs_code: "1".to_string(),
            name: "WBS A".to_string(),
            parent_wbs_id: None,
            display_order: 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        WbsElement {
            wbs_id: WbsId::new("WBS-B").unwrap(),
            project_id: proj_id.clone(),
            wbs_code: "2".to_string(),
            name: "WBS B".to_string(),
            parent_wbs_id: None,
            display_order: 2,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    model.resources = vec![
        Resource {
            resource_id: ResourceId::new("RES-A").unwrap(),
            project_id: proj_id.clone(),
            resource_code: "RA".to_string(),
            name: "Crew A".to_string(),
            description: None,
            resource_type: ResourceType::Labor,
            unit_of_measure: ResourceUnit::Hours,
            default_calendar_id: None,
            default_currency: Some(usd_code()),
            unit_cost: CostAmount::Known(usd("75")),
            adapter_extensions: BTreeMap::new(),
        },
        Resource {
            resource_id: ResourceId::new("RES-B").unwrap(),
            project_id: proj_id.clone(),
            resource_code: "RB".to_string(),
            name: "Crane B".to_string(),
            description: None,
            resource_type: ResourceType::Equipment,
            unit_of_measure: ResourceUnit::EquipmentHours,
            default_calendar_id: None,
            default_currency: Some(usd_code()),
            unit_cost: CostAmount::Known(usd("150")),
            adapter_extensions: BTreeMap::new(),
        },
    ];
    model.activities = vec![
        make_activity(
            &proj_id,
            "A1",
            Some("WBS-A"),
            None,
            None,
            16,
            CostAmount::Unknown { reason: None },
            CostAmount::Known(usd("0")),
            CostAmount::Unknown { reason: None },
        ),
        make_activity(
            &proj_id,
            "A2",
            Some("WBS-B"),
            None,
            None,
            24,
            CostAmount::Unknown { reason: None },
            CostAmount::Known(usd("0")),
            CostAmount::Unknown { reason: None },
        ),
    ];
    model.resource_assignments = vec![
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-1").unwrap(),
            project_id: proj_id.clone(),
            activity_id: ActivityId::new("A1").unwrap(),
            resource_id: ResourceId::new("RES-A").unwrap(),
            cost_account_id: None,
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(dec("16")),
            actual_quantity: Some(dec("0")),
            remaining_quantity: Some(dec("16")),
            planned_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Known(usd("0")),
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-2").unwrap(),
            project_id: proj_id.clone(),
            activity_id: ActivityId::new("A2").unwrap(),
            resource_id: ResourceId::new("RES-B").unwrap(),
            cost_account_id: None,
            unit_of_measure: ResourceUnit::EquipmentHours,
            planned_quantity: Some(dec("10")),
            actual_quantity: Some(dec("0")),
            remaining_quantity: Some(dec("10")),
            planned_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Known(usd("0")),
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        },
    ];
    model.dependencies = vec![Dependency {
        dependency_id: DependencyId::new("DEP-1").unwrap(),
        project_id: proj_id.clone(),
        predecessor_activity_id: ActivityId::new("A1").unwrap(),
        successor_activity_id: ActivityId::new("A2").unwrap(),
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
        adapter_extensions: BTreeMap::new(),
    }];
    model.constraints = vec![ScheduleConstraint {
        constraint_id: ConstraintId::new("CON-1").unwrap(),
        project_id: proj_id,
        scope: ConstraintScope::Activity(ActivityId::new("A1").unwrap()),
        constraint_type: ConstraintType::StartOnOrAfter,
        strength: ConstraintStrength::Hard,
        constraint_date: Some(utc_dt(2026, 5, 4, 8, 0)),
        description: None,
        source: None,
        metadata: BTreeMap::new(),
    }];

    let cpm_out = calculate_schedule(&model).unwrap();

    let cfg_t1 = CostEngineConfig {
        calculated_at: Some(TimestampUtc::from_ymd_hms(2026, 5, 1, 10, 0, 0).unwrap()),
        ..Default::default()
    };
    let cfg_t2 = CostEngineConfig {
        calculated_at: Some(TimestampUtc::from_ymd_hms(2030, 1, 1, 0, 0, 0).unwrap()),
        ..Default::default()
    };

    let out_t1 = CostEngine::calculate_with_cpm(&model, &cpm_out.result, &cfg_t1).unwrap();
    let out_t2 = CostEngine::calculate_with_cpm(&model, &cpm_out.result, &cfg_t2).unwrap();
    assert_eq!(
        out_t1.canonical_cost_result_sha256,
        out_t2.canonical_cost_result_sha256
    );

    CostEngine::verify_provenance(&model, Some(&cpm_out.result), &out_t1.result).unwrap();

    let json = serde_json::to_string_pretty(&out_t1.result).unwrap();
    let roundtrip: cemp_schedule::CostCalculationResult = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtrip, out_t1.result);

    let mut shuffled = model.clone();
    shuffled.activities.reverse();
    shuffled.resources.reverse();
    shuffled.resource_assignments.reverse();
    shuffled.wbs.reverse();
    let cpm_shuffled = calculate_schedule(&shuffled).unwrap();
    let out_shuffled =
        CostEngine::calculate_with_cpm(&shuffled, &cpm_shuffled.result, &cfg_t1).unwrap();
    assert_eq!(
        out_t1.canonical_cost_result_sha256,
        out_shuffled.canonical_cost_result_sha256
    );

    let mut modified_model = model.clone();
    modified_model.activities[0].original_duration = ScheduleDuration::from_hours(24).unwrap();
    let stale_hash_err = CostEngine::calculate_with_cpm(&modified_model, &cpm_out.result, &cfg_t1);
    assert!(matches!(
        stale_hash_err,
        Err(CostEngineError::Schedule(
            ScheduleEngineError::StaleModelHash { .. }
        ))
    ));

    modified_model.activities[0].original_duration = ScheduleDuration::from_hours(16).unwrap();
    modified_model.revision.schedule_revision = 99;
    let stale_rev_err = CostEngine::verify_provenance(&modified_model, None, &out_t1.result);
    assert!(matches!(
        stale_rev_err,
        Err(CostEngineError::StaleRevision { .. })
    ));
}
