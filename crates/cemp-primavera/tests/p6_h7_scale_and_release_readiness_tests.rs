//! P6-H7 Scale (100, 1,000, 5,000, 10,000 activities with enterprise dictionaries & long chains)
//! and malformed/oversized release gate checks.

use cemp_primavera::{
    build_synthetic_test_xer_template, export_schedule_model_to_xer, read_and_map_xer_bytes,
    CompatibilityGatePolicy, PrimaveraExportMode, PrimaveraExportVersion, XerEncoding,
    XerExportOptions, XerParseMode, XerReadError, XerReadOptions, XerSecurityLimits,
};
use cemp_schedule::{
    calculate_schedule, Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId,
    CalendarType, CostAccount, CostAccountId, CostAmount, CurrencyCode, Dependency, DependencyId,
    ExactDecimal, LagCalendarBasis, LocalCalendarDateTime, Money, PercentCompleteType, Project,
    ProjectId, RelationshipType, Resource, ResourceAssignment, ResourceAssignmentId, ResourceId,
    ResourceType, ResourceUnit, ScheduleAuthorityStatus, ScheduleDateTime, ScheduleDuration,
    ScheduleMode, ScheduleModel, SignedDuration, SourceProvenance, TimeOfDay, TimeZoneId,
    WbsElement, WbsId, WorkingInterval, WorkingWeek,
};
use chrono::{NaiveDate, NaiveTime};
use std::collections::BTreeMap;
use std::time::Instant;

fn generate_enterprise_scale_model(n: usize) -> ScheduleModel {
    let proj_id = ProjectId::new(format!("PRJ-H7-{n}")).unwrap();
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
        project_code: format!("H7-SCALE-{n}"),
        name: format!("P6-H7 Enterprise Scale ({n} activities)"),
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
        default_working_week: WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
            TimeOfDay::new(8, 0, 0).unwrap(),
            TimeOfDay::new(16, 0, 0).unwrap(),
        )]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        time_zone: TimeZoneId::utc(),
        adapter_extensions: BTreeMap::new(),
    };

    let wbs_count = (n / 50).clamp(1, 100);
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
            name: format!("Package {w:04}"),
            parent_wbs_id: Some(root_wbs_id.clone()),
            display_order: (w + 2) as u32,
            description: None,
            adapter_extensions: BTreeMap::new(),
        });
    }

    let cost_accounts: Vec<CostAccount> = (0..10)
        .map(|i| CostAccount {
            cost_account_id: CostAccountId::new(format!("CA-{i:02}")).unwrap(),
            project_id: proj_id.clone(),
            account_code: format!("ACCT-{i:02}"),
            name: format!("Cost Account {i:02}"),
            parent_cost_account_id: None,
            description: None,
            adapter_extensions: BTreeMap::new(),
        })
        .collect();

    let resources: Vec<Resource> = (0..10)
        .map(|i| Resource {
            resource_id: ResourceId::new(format!("RES-{i:02}")).unwrap(),
            project_id: proj_id.clone(),
            resource_code: format!("R{i:02}"),
            name: format!("Enterprise Crew {i:02}"),
            description: None,
            resource_type: ResourceType::Labor,
            unit_of_measure: ResourceUnit::Hours,
            default_calendar_id: Some(cal_id.clone()),
            default_currency: Some(curr.clone()),
            unit_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(120), curr.clone())),
            adapter_extensions: BTreeMap::new(),
        })
        .collect();

    let unknown_cost = || CostAmount::unknown_with_reason("Carried on TASKRSRC");
    let mut activities = Vec::with_capacity(n);
    let mut dependencies = Vec::with_capacity(n.saturating_sub(1));
    let mut assignments = Vec::with_capacity(n / 4);

    for i in 0..n {
        let act_id = ActivityId::new(format!("ACT-{i:05}")).unwrap();
        let wbs_idx = i % wbs_count;
        let ca_idx = i % cost_accounts.len();
        activities.push(Activity {
            activity_id: act_id.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(WbsId::new(format!("WBS-{wbs_idx:04}")).unwrap()),
            activity_code: format!("A{i:05}"),
            name: format!("Activity Work #{i}"),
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
            cost_account_id: Some(cost_accounts[ca_idx].cost_account_id.clone()),
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        });

        // Long chain linking every activity into deterministic DAG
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

        if i % 4 == 0 {
            let r_idx = i % resources.len();
            assignments.push(ResourceAssignment {
                resource_assignment_id: ResourceAssignmentId::new(format!("RA-{i:05}")).unwrap(),
                project_id: proj_id.clone(),
                activity_id: act_id,
                resource_id: resources[r_idx].resource_id.clone(),
                cost_account_id: Some(cost_accounts[ca_idx].cost_account_id.clone()),
                unit_of_measure: ResourceUnit::Hours,
                planned_quantity: Some(ExactDecimal::from_i64(8)),
                actual_quantity: None,
                remaining_quantity: Some(ExactDecimal::from_i64(8)),
                planned_cost: CostAmount::known(Money::new(
                    ExactDecimal::from_i64(960),
                    curr.clone(),
                )),
                actual_cost: CostAmount::known_zero(curr.clone()),
                remaining_cost: CostAmount::known(Money::new(
                    ExactDecimal::from_i64(960),
                    curr.clone(),
                )),
                adapter_extensions: BTreeMap::new(),
            });
        }
    }

    let mut model = ScheduleModel::new(project);
    model.wbs = wbs;
    model.cost_accounts = cost_accounts;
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
fn p6_h7_scale_cpm_xer_export_and_ingest_100_to_10000_activities() {
    let tpl = build_synthetic_test_xer_template(&PrimaveraExportVersion::P6R23_12);
    let xer_opts = XerExportOptions {
        target_version: PrimaveraExportVersion::P6R23_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        template: Some(tpl),
        ..Default::default()
    };

    for n in [100usize, 1_000, 5_000, 10_000] {
        let model = generate_enterprise_scale_model(n);

        let t_cpm = Instant::now();
        let cpm_out = calculate_schedule(&model).expect("CPM scale passes");
        let cpm_ms = t_cpm.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(cpm_out.result.activity_results.len(), n);

        let t_xer = Instant::now();
        let xer_res = export_schedule_model_to_xer(&model, &xer_opts, None, None)
            .expect("XER scale export passes");
        let xer_ms = t_xer.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(xer_res.manifest.entity_counts.activity_count, n);
        assert!(xer_res.validation_report.xer_round_trip_audited);

        let read_opts = XerReadOptions {
            parse_mode: XerParseMode::Strict,
            encoding: XerEncoding::Auto,
            selected_project_id: None,
            limits: XerSecurityLimits::default(),
            compute_cpm_after_import: false,
            imported_at: None,
        };
        let t_ingest = Instant::now();
        let read_res = read_and_map_xer_bytes(&xer_res.bytes, &read_opts)
            .expect("XER scale ingest/audit/map passes");
        let ingest_ms = t_ingest.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(read_res.model.activities.len(), n);

        println!(
            "[P6-H7 SCALE n={n}] cpm={cpm_ms:.2}ms xer_export={xer_ms:.2}ms ({} bytes) xer_ingest={ingest_ms:.2}ms",
            xer_res.bytes.len()
        );
    }
}

#[test]
fn p6_h7_malformed_and_oversized_xer_release_bounds() {
    let malformed = b"NOT_AN_ERMHDR\n%T\tTASK\n";
    let err = read_and_map_xer_bytes(malformed, &XerReadOptions::default())
        .expect_err("malformed XER without ERMHDR must fail closed");
    assert!(matches!(err, XerReadError::Parse(_)));

    let oversized = vec![b'A'; 4096];
    let tight_limits = XerSecurityLimits {
        max_file_bytes: 1024,
        ..XerSecurityLimits::default()
    };
    let read_opts = XerReadOptions {
        limits: tight_limits,
        ..XerReadOptions::default()
    };
    let size_err = read_and_map_xer_bytes(&oversized, &read_opts)
        .expect_err("oversized XER exceeding max_file_bytes must fail closed");
    let size_msg = size_err.to_string().to_lowercase();
    assert!(
        size_msg.contains("size")
            || size_msg.contains("limit")
            || size_msg.contains("exceed")
            || size_msg.contains("byte"),
        "Expected size/limit error, got: {size_msg}"
    );
}
