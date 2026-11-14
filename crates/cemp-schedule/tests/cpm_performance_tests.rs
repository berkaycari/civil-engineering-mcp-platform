//! Deterministic scalability tests for 100, 1,000, and 10,000 activity networks.

use cemp_schedule::{
    run_cpm, Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId,
    CalendarType, CostAmount, CpmConfig, CurrencyCode, Dependency, DependencyId, LagCalendarBasis,
    PercentComplete, PercentCompleteType, Project, ProjectId, RelationshipType, ScheduleDateTime,
    ScheduleDuration, ScheduleEngine, ScheduleMode, ScheduleModel, SignedDuration, TimeOfDay,
    TimeZoneId, WbsElement, WbsId, WorkingInterval, WorkingWeek,
};
use std::collections::BTreeMap;
use std::time::Instant;

fn build_synthetic_network(activity_count: usize) -> ScheduleModel {
    let cal_id = CalendarId::new("CAL-5D").unwrap();
    let wbs_id = WbsId::new("WBS-MAIN").unwrap();
    let proj_id = ProjectId::new("PRJ-PERF").unwrap();

    let cal = Calendar {
        calendar_id: cal_id.clone(),
        project_id: proj_id.clone(),
        name: "Standard 5-Day 8h".to_string(),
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

    let mut activities = Vec::with_capacity(activity_count);
    let mut dependencies = Vec::with_capacity(activity_count * 2);
    let dur = ScheduleDuration::from_hours(8).unwrap();

    for i in 0..activity_count {
        let aid = ActivityId::new(format!("ACT-{i:05}")).unwrap();
        activities.push(Activity {
            activity_id: aid.clone(),
            project_id: proj_id.clone(),
            activity_code: format!("A{i:05}"),
            name: format!("Activity {i}"),
            description: None,
            wbs_id: Some(wbs_id.clone()),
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
            cost_account_id: None,
            budgeted_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Unknown { reason: None },
            remaining_cost: CostAmount::Unknown { reason: None },
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        });

        // Connect layered DAG: each node depends on previous node in its lane + cross-lane every 10th node
        if i >= 10 {
            let pred = ActivityId::new(format!("ACT-{:05}", i - 10)).unwrap();
            dependencies.push(Dependency {
                dependency_id: DependencyId::new(format!("DEP-L-{i:05}")).unwrap(),
                project_id: proj_id.clone(),
                predecessor_activity_id: pred,
                successor_activity_id: aid.clone(),
                relationship_type: RelationshipType::Fs,
                lag: SignedDuration::ZERO,
                lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
                adapter_extensions: BTreeMap::new(),
            });
        }
        if i > 0 && i % 10 != 0 {
            let pred = ActivityId::new(format!("ACT-{:05}", i - 1)).unwrap();
            dependencies.push(Dependency {
                dependency_id: DependencyId::new(format!("DEP-X-{i:05}")).unwrap(),
                project_id: proj_id.clone(),
                predecessor_activity_id: pred,
                successor_activity_id: aid,
                relationship_type: if i % 5 == 0 {
                    RelationshipType::Ss
                } else {
                    RelationshipType::Fs
                },
                lag: SignedDuration::ZERO,
                lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
                adapter_extensions: BTreeMap::new(),
            });
        }
    }

    let project = Project {
        project_id: proj_id.clone(),
        project_code: "PRJ-PERF".to_string(),
        name: "Scalability Test".to_string(),
        description: None,
        project_start: Some(ScheduleDateTime::date(2026, 3, 2).unwrap()),
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: Some(cal_id),
        base_currency: CurrencyCode::new("USD").unwrap(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };
    let mut model = ScheduleModel::new(project);
    model.wbs = vec![WbsElement {
        wbs_id,
        project_id: proj_id,
        wbs_code: "1".to_string(),
        name: "Main WBS".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    model.activities = activities;
    model.dependencies = dependencies;
    model.calendars = vec![cal];
    model
}

#[test]
fn cpm_scales_cleanly_at_100_1000_and_10000_activities() {
    for count in [100_usize, 1_000, 10_000] {
        let model = build_synthetic_network(count);

        let t_cpm = Instant::now();
        let cpm_out = run_cpm(&model, &CpmConfig::default()).unwrap();
        let cpm_ms = t_cpm.elapsed().as_millis();

        assert_eq!(cpm_out.result.activity_results.len(), count);
        assert!(!cpm_out.result.critical_paths.is_empty());

        let t_full = Instant::now();
        let full_out = ScheduleEngine::calculate(&model).unwrap();
        let full_ms = t_full.elapsed().as_millis();

        assert_eq!(full_out.result.activity_results.len(), count);
        eprintln!(
            "[CPM benchmark] activities={count}, deps={}, run_cpm={cpm_ms}ms, full_calculate={full_ms}ms",
            model.dependencies.len()
        );
    }
}
