use cemp_primavera::{
    build_synthetic_test_xer_template, export_schedule_model_to_pmxml,
    export_schedule_model_to_xer, CompatibilityGatePolicy, PmxmlExportOptions, PrimaveraExportMode,
    PrimaveraExportVersion, XerExportOptions,
};
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId, CalendarType,
    CostAmount, CurrencyCode, Dependency, DependencyId, ExactDecimal, LagCalendarBasis,
    LocalCalendarDateTime, Money, PercentCompleteType, Project, ProjectId, RelationshipType,
    Resource, ResourceAssignment, ResourceAssignmentId, ResourceId, ResourceType, ResourceUnit,
    ScheduleAuthorityStatus, ScheduleDateTime, ScheduleDuration, ScheduleMode, ScheduleModel,
    SignedDuration, SourceProvenance, TimeOfDay, TimeZoneId, WbsElement, WbsId, WorkingInterval,
    WorkingWeek,
};
use chrono::{NaiveDate, NaiveTime};
use std::collections::BTreeMap;
use std::time::Instant;

fn generate_scale_model(n: usize) -> ScheduleModel {
    let proj_id = ProjectId::new(format!("PRJ-SCALE-{n}")).unwrap();
    let cal_id = CalendarId::new("CAL-STD").unwrap();
    let curr = CurrencyCode::new("TRY").unwrap();
    let start_dt = ScheduleDateTime::LocalDateTime {
        date_time: LocalCalendarDateTime(
            NaiveDate::from_ymd_opt(2026, 8, 1)
                .unwrap()
                .and_time(NaiveTime::from_hms_opt(8, 0, 0).unwrap()),
        ),
        time_zone: Some(TimeZoneId::utc()),
    };

    let project = Project {
        project_id: proj_id.clone(),
        project_code: format!("SCALE-{n}"),
        name: format!("Scale Verification Schedule ({n} activities)"),
        description: None,
        project_start: Some(start_dt.clone()),
        planned_project_finish: None,
        data_date: Some(start_dt),
        default_calendar_id: Some(cal_id.clone()),
        base_currency: curr.clone(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let cal = Calendar {
        calendar_id: cal_id.clone(),
        project_id: proj_id.clone(),
        name: "Standard 5-Day".to_string(),
        calendar_type: CalendarType::Global,
        default_working_week: WorkingWeek::five_day_mon_fri(vec![
            WorkingInterval::new(
                TimeOfDay::new(8, 0, 0).unwrap(),
                TimeOfDay::new(12, 0, 0).unwrap(),
            ),
            WorkingInterval::new(
                TimeOfDay::new(13, 0, 0).unwrap(),
                TimeOfDay::new(17, 0, 0).unwrap(),
            ),
        ]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        time_zone: TimeZoneId::utc(),
        adapter_extensions: BTreeMap::new(),
    };

    let wbs_count = (n / 25).max(1);
    let mut wbs = Vec::with_capacity(wbs_count + 1);
    let root_wbs_id = WbsId::new("WBS-ROOT").unwrap();
    wbs.push(WbsElement {
        wbs_id: root_wbs_id.clone(),
        project_id: proj_id.clone(),
        wbs_code: "ROOT".to_string(),
        name: "Project Root".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    });
    for w in 0..wbs_count {
        wbs.push(WbsElement {
            wbs_id: WbsId::new(format!("WBS-{w:04}")).unwrap(),
            project_id: proj_id.clone(),
            wbs_code: format!("W{w:04}"),
            name: format!("Section {w:04}"),
            parent_wbs_id: Some(root_wbs_id.clone()),
            display_order: (w + 2) as u32,
            description: None,
            adapter_extensions: BTreeMap::new(),
        });
    }

    let rsrc_id = ResourceId::new("R-CREW").unwrap();
    let resources = vec![Resource {
        resource_id: rsrc_id.clone(),
        project_id: proj_id.clone(),
        resource_code: "CREW-A".to_string(),
        name: "Structural Crew A".to_string(),
        description: None,
        resource_type: ResourceType::Labor,
        unit_of_measure: ResourceUnit::Hours,
        default_calendar_id: Some(cal_id.clone()),
        default_currency: Some(curr.clone()),
        unit_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(150), curr.clone())),
        adapter_extensions: BTreeMap::new(),
    }];

    let unknown_cost = || CostAmount::unknown_with_reason("Carried on TASKRSRC");
    let mut activities = Vec::with_capacity(n);
    let mut dependencies = Vec::with_capacity(n.saturating_sub(1));
    let mut assignments = Vec::with_capacity(n / 2);

    for i in 0..n {
        let act_id = ActivityId::new(format!("ACT-{i:05}")).unwrap();
        let wbs_idx = i % wbs_count;
        activities.push(Activity {
            activity_id: act_id.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(WbsId::new(format!("WBS-{wbs_idx:04}")).unwrap()),
            activity_code: format!("A{i:05}"),
            name: format!("Concrete Element Work #{i}"),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_hours(8).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(8).unwrap()),
            actual_duration: None,
            percent_complete: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: None,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        });

        if i > 0 {
            let prev = ActivityId::new(format!("ACT-{:05}", i - 1)).unwrap();
            dependencies.push(Dependency {
                dependency_id: DependencyId::new(format!("DEP-{i:05}")).unwrap(),
                project_id: proj_id.clone(),
                predecessor_activity_id: prev,
                successor_activity_id: act_id.clone(),
                relationship_type: RelationshipType::Fs,
                lag: SignedDuration::from_seconds(0),
                lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
                adapter_extensions: BTreeMap::new(),
            });
        }

        if i % 2 == 0 {
            assignments.push(ResourceAssignment {
                resource_assignment_id: ResourceAssignmentId::new(format!("RA-{i:05}")).unwrap(),
                project_id: proj_id.clone(),
                activity_id: act_id,
                resource_id: rsrc_id.clone(),
                cost_account_id: None,
                unit_of_measure: ResourceUnit::Hours,
                planned_quantity: Some(ExactDecimal::from_i64(8)),
                actual_quantity: None,
                remaining_quantity: Some(ExactDecimal::from_i64(8)),
                planned_cost: CostAmount::known(Money::new(
                    ExactDecimal::from_i64(1200),
                    curr.clone(),
                )),
                actual_cost: CostAmount::known_zero(curr.clone()),
                remaining_cost: CostAmount::known(Money::new(
                    ExactDecimal::from_i64(1200),
                    curr.clone(),
                )),
                adapter_extensions: BTreeMap::new(),
            });
        }
    }

    let mut model = ScheduleModel::new(project);
    model.wbs = wbs;
    model.calendars = vec![cal];
    model.activities = activities;
    model.dependencies = dependencies;
    model.resources = resources;
    model.resource_assignments = assignments;
    model.authority_status = ScheduleAuthorityStatus::ModelSchemaValidated;
    let sha = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(sha);
    model
}

#[test]
fn scale_export_and_self_validate_100_1000_5000_activities_xer_and_pmxml() {
    let tpl = build_synthetic_test_xer_template(&PrimaveraExportVersion::P6R22_12);
    let xer_opts = XerExportOptions {
        target_version: PrimaveraExportVersion::P6R22_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        template: Some(tpl),
        ..Default::default()
    };
    let pmxml_opts = PmxmlExportOptions {
        target_version: PrimaveraExportVersion::P6R22_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        ..Default::default()
    };

    for n in [100usize, 1_000, 5_000] {
        let model = generate_scale_model(n);

        let t_xer = Instant::now();
        let xer_res = export_schedule_model_to_xer(&model, &xer_opts, None, None)
            .expect("XER scale export passes");
        let xer_ms = t_xer.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(xer_res.manifest.entity_counts.activity_count, n);
        assert!(xer_res.validation_report.xer_round_trip_audited);

        let t_xml = Instant::now();
        let xml_res = export_schedule_model_to_pmxml(&model, &pmxml_opts, None, None)
            .expect("PMXML scale export passes");
        let xml_ms = t_xml.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(xml_res.manifest.entity_counts.activity_count, n);
        assert!(xml_res.validation_report.pmxml_profile_validated);

        println!(
            "[SCALE n={n}] XER: {xer_ms:.2} ms ({} bytes) | PMXML: {xml_ms:.2} ms ({} bytes)",
            xer_res.bytes.len(),
            xml_res.bytes.len()
        );
    }
}
