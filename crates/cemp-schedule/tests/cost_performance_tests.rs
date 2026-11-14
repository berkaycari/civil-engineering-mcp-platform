//! Deterministic scalability tests for M7.3 budget, resource costing, aggregation,
//! and time-phased cash-flow generation at 100, 1,000, and 10,000 activities.

use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, ActualRateAssumptionPolicy, Calendar,
    CalendarId, CalendarType, CashFlowConfig, CashFlowGranularity, CashFlowScenario, CostAccount,
    CostAccountId, CostAmount, CostCompositionPolicy, CostEngine, CostEngineConfig, CurrencyCode,
    Dependency, DependencyId, ExactDecimal, LagCalendarBasis, Money, PercentComplete,
    PercentCompleteType, Project, ProjectId, RelationshipType, Resource, ResourceAssignment,
    ResourceAssignmentId, ResourceId, ResourceType, ResourceUnit, RoundingMode, ScheduleDateTime,
    ScheduleDuration, ScheduleMode, ScheduleModel, SignedDuration, TimeOfDay, TimeZoneId,
    WbsElement, WbsId, WorkingInterval, WorkingWeek,
};
use std::collections::BTreeMap;
use std::time::Instant;

fn dec(s: &str) -> ExactDecimal {
    ExactDecimal::parse(s).unwrap()
}

fn usd_code() -> CurrencyCode {
    CurrencyCode::new("USD").unwrap()
}

fn usd(s: &str) -> Money {
    Money::new(dec(s), usd_code())
}

fn build_cost_scale_model(activity_count: usize) -> ScheduleModel {
    let proj_id = ProjectId::new("PRJ-COST-SCALE").unwrap();
    let cal_id = CalendarId::new("CAL-5D").unwrap();
    let root_wbs = WbsId::new("WBS-ROOT").unwrap();

    let project = Project {
        project_id: proj_id.clone(),
        project_code: "SCALE".to_string(),
        name: format!("Cost Scalability Network ({activity_count} activities)"),
        description: None,
        project_start: Some(
            ScheduleDateTime::local(2026, 3, 2, 8, 0, 0, Some(TimeZoneId::utc())).unwrap(),
        ),
        planned_project_finish: None,
        data_date: Some(
            ScheduleDateTime::local(2026, 3, 2, 8, 0, 0, Some(TimeZoneId::utc())).unwrap(),
        ),
        default_calendar_id: Some(cal_id.clone()),
        base_currency: usd_code(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let cal = Calendar {
        calendar_id: cal_id,
        project_id: proj_id.clone(),
        name: "5D 8h UTC".to_string(),
        calendar_type: CalendarType::Project,
        time_zone: TimeZoneId::utc(),
        default_working_week: WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
            TimeOfDay::hm(8, 0).unwrap(),
            TimeOfDay::hm(16, 0).unwrap(),
        )]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        adapter_extensions: BTreeMap::new(),
    };

    let mut wbs = vec![WbsElement {
        wbs_id: root_wbs.clone(),
        project_id: proj_id.clone(),
        wbs_code: "1".to_string(),
        name: "Root".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    for lane in 0..10 {
        wbs.push(WbsElement {
            wbs_id: WbsId::new(format!("WBS-L{lane}")).unwrap(),
            project_id: proj_id.clone(),
            wbs_code: format!("1.{lane}"),
            name: format!("Lane {lane}"),
            parent_wbs_id: Some(root_wbs.clone()),
            display_order: lane as u32 + 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        });
    }

    let ca_id = CostAccountId::new("CA-OPS").unwrap();
    let cost_accounts = vec![CostAccount {
        cost_account_id: ca_id.clone(),
        project_id: proj_id.clone(),
        account_code: "1000".to_string(),
        name: "Field Operations".to_string(),
        parent_cost_account_id: None,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];

    let res_lab = Resource {
        resource_id: ResourceId::new("RES-LAB").unwrap(),
        project_id: proj_id.clone(),
        resource_code: "LAB".to_string(),
        name: "Crew".to_string(),
        description: None,
        resource_type: ResourceType::Labor,
        unit_of_measure: ResourceUnit::Hours,
        default_calendar_id: None,
        default_currency: Some(usd_code()),
        unit_cost: CostAmount::Known(usd("50")),
        adapter_extensions: BTreeMap::new(),
    };
    let res_mat = Resource {
        resource_id: ResourceId::new("RES-MAT").unwrap(),
        project_id: proj_id.clone(),
        resource_code: "MAT".to_string(),
        name: "Concrete".to_string(),
        description: None,
        resource_type: ResourceType::Material,
        unit_of_measure: ResourceUnit::CubicMeters,
        default_calendar_id: None,
        default_currency: Some(usd_code()),
        unit_cost: CostAmount::Known(usd("120")),
        adapter_extensions: BTreeMap::new(),
    };

    let dur = ScheduleDuration::from_hours(16).unwrap();
    let mut activities = Vec::with_capacity(activity_count);
    let mut dependencies = Vec::with_capacity(activity_count * 2);
    let mut assignments = Vec::with_capacity(activity_count * 2);

    for i in 0..activity_count {
        let aid = ActivityId::new(format!("ACT-{i:05}")).unwrap();
        let lane_wbs = WbsId::new(format!("WBS-L{}", i % 10)).unwrap();

        activities.push(Activity {
            activity_id: aid.clone(),
            project_id: proj_id.clone(),
            activity_code: format!("A{i:05}"),
            name: format!("Scale Activity {i}"),
            description: None,
            wbs_id: Some(lane_wbs),
            activity_type: ActivityType::TaskDependent,
            original_duration: dur,
            remaining_duration: Some(dur),
            actual_duration: Some(ScheduleDuration::ZERO),
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: None,
            cost_account_id: Some(ca_id.clone()),
            budgeted_cost: CostAmount::Known(usd("1400")),
            actual_cost: CostAmount::Known(usd("0")),
            remaining_cost: CostAmount::Known(usd("1400")),
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        });

        assignments.push(ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new(format!("ASN-L-{i:05}")).unwrap(),
            project_id: proj_id.clone(),
            activity_id: aid.clone(),
            resource_id: res_lab.resource_id.clone(),
            cost_account_id: Some(ca_id.clone()),
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(dec("16")),
            actual_quantity: Some(dec("0")),
            remaining_quantity: Some(dec("16")),
            planned_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Known(usd("0")),
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        });
        assignments.push(ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new(format!("ASN-M-{i:05}")).unwrap(),
            project_id: proj_id.clone(),
            activity_id: aid.clone(),
            resource_id: res_mat.resource_id.clone(),
            cost_account_id: Some(ca_id.clone()),
            unit_of_measure: ResourceUnit::CubicMeters,
            planned_quantity: Some(dec("5")),
            actual_quantity: Some(dec("0")),
            remaining_quantity: Some(dec("5")),
            planned_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Known(usd("0")),
            remaining_cost: CostAmount::Unknown { reason: None },
            adapter_extensions: BTreeMap::new(),
        });

        if i >= 10 {
            let pred = ActivityId::new(format!("ACT-{:05}", i - 10)).unwrap();
            dependencies.push(Dependency {
                dependency_id: DependencyId::new(format!("DEP-L-{i:05}")).unwrap(),
                project_id: proj_id.clone(),
                predecessor_activity_id: pred,
                successor_activity_id: aid,
                relationship_type: RelationshipType::Fs,
                lag: SignedDuration::ZERO,
                lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
                adapter_extensions: BTreeMap::new(),
            });
        }
    }

    let mut model = ScheduleModel::new(project);
    model.calendars = vec![cal];
    model.wbs = wbs;
    model.cost_accounts = cost_accounts;
    model.resources = vec![res_lab, res_mat];
    model.activities = activities;
    model.resource_assignments = assignments;
    model.dependencies = dependencies;
    model
}

#[test]
fn cost_and_cashflow_engine_scales_cleanly_at_100_1000_and_10000_activities() {
    let cfg = CostEngineConfig {
        actual_rate_policy: ActualRateAssumptionPolicy::AllowStaticResourceRateWithAudit,
        composition_policy: CostCompositionPolicy::ResourceDetailTakesPrecedence,
        fx: None,
        cash_flow: CashFlowConfig {
            granularity: CashFlowGranularity::Monthly,
            allocation_scale: 2,
            rounding: RoundingMode::HalfUp,
        },
        cpm: Default::default(),
        calculated_at: None,
    };

    for &count in &[100_usize, 1_000, 10_000] {
        let model = build_cost_scale_model(count);
        let t0 = Instant::now();
        let output = CostEngine::calculate_with_config(&model, &cfg).unwrap();
        let elapsed_ms = t0.elapsed().as_millis();

        let expected_total = ExactDecimal::from_i64((count as i64) * 1400);
        assert_eq!(
            output
                .result
                .aggregation
                .project_totals
                .planned
                .known_totals_by_currency[&usd_code()],
            expected_total
        );
        assert!(
            output
                .result
                .aggregation
                .reconciliation
                .project_matches_wbs_rollup
        );
        assert_eq!(
            output.result.cash_flow.scenario_reconciliation_totals[&CashFlowScenario::PlannedEarly]
                [&usd_code()],
            expected_total
        );

        let periods = output.result.cash_flow.timeline.len();
        eprintln!(
            "[M7.3 Scale Benchmark] activities={count} assignments={} periods={periods} elapsed_ms={elapsed_ms}",
            count * 2
        );
    }
}
