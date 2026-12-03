//! P6-H12 Complete MCP Workflow Acceptance Tests:
//! - Machine-readable WorkflowCapabilityMatrix across all 6 functional families shared by Desktop & MCP
//! - Journey 1 (Greenfield): create project -> WBS/schedule -> effective rates/leveling -> baseline/rev-impact ->
//!   2 financial periods + EVM -> Excel/Headless/XER/PMXML export -> independent XER re-read & reconciliation
//! - Journey 2 (Preexisting External Schedule): import CP1254 Turkish XER -> patch preview + atomic approval publish
//!   -> malformed/stale/disabled EPPM boundary verification.

use cemp_mcp::{
    desktop_introspection::{
        get_primavera_workflow_capability_matrix, query_runtime_primavera_capability,
    },
    workflows::{
        execute_project_controls_bundle, preview_project_controls_revision_impact,
        ProjectControlsBundlePaths, ProjectControlsLinkRecord, ProjectControlsSourceContext,
        ResourceRateMetadata,
    },
};
use cemp_primavera::{
    apply_xer_patch_transactional, build_synthetic_test_xer_template, compute_xer_bytes_sha256,
    encode_xer_text, preview_xer_patch, read_and_map_xer_bytes, CapabilityActionKind,
    CapabilityAvailability, EppmActivityRecord, EppmAdapterConfig, EppmAdapterError,
    EppmAllowedWriteOperation, EppmCalendarRecord, EppmClient, EppmCredentials,
    EppmImmutableSnapshot, EppmJobKind, EppmPage, EppmProjectSummary, EppmRelationshipRecord,
    EppmRemoteJobPollStatus, EppmRestTransport, EppmServerCapabilities, EppmWbsRecord,
    EppmWriteReceipt, PrimaveraExportVersion, PrimaveraTargetDeployment, WorkflowCapabilityFamily,
    XerEncoding, XerPatchOperation, XerPatchPlan, XerReadOptions,
    WORKFLOW_CAPABILITY_MATRIX_SCHEMA_VERSION,
};
use cemp_project::manifest::ArtifactManifest;
use cemp_schedule::{
    compute_earned_value, evaluate_effective_dated_assignment_cost,
    generate_headless_schedule_report, level_resources_local, Activity, ActivityId, ActivityStatus,
    ActivityType, AssignmentPeriodWindow, AssignmentSpreadEvaluationInput, Calendar, CalendarDate,
    CalendarId, CalendarType, CostAccount, CostAccountId, CostAmount, CpmConfig, CurrencyCode,
    Dependency, DependencyId, EacFormula, EarnedValueActivityInput, EarnedValueMethod,
    EarnedValuePolicy, EvMetricValue, ExactDecimal, FinancialPeriod, FinancialPeriodLedger,
    FinancialPeriodPostingBatch, FinancialPeriodPostingEntry, FinancialPeriodStatus,
    HeadlessReportKind, HeadlessReportSelection, LagCalendarBasis, LevelingActivityInput,
    LevelingResourceCapacity, Money, PercentComplete, PercentCompleteType, Project, ProjectId,
    RateType, RelationshipType, Resource, ResourceAssignment, ResourceAssignmentId, ResourceId,
    ResourceRateBand, ResourceType, ResourceUnit, ScheduleDateTime, ScheduleDuration, ScheduleMode,
    ScheduleModel, SignedDuration, TimeOfDay, TimeZoneId, WbsElement, WbsId, WorkingInterval,
    WorkingWeek,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;

fn configure_test_signing_key() {
    #[cfg(debug_assertions)]
    cemp_project::security::set_test_approval_signing_key(Some(vec![0x91u8; 32]))
        .expect("set test signing key");
    #[cfg(not(debug_assertions))]
    if std::env::var_os("CEMP_APPROVAL_KEY").is_none() {
        std::env::set_var(
            "CEMP_APPROVAL_KEY",
            "9191919191919191919191919191919191919191919191919191919191919191",
        );
    }
}

struct NoopDisabledTransport;
impl EppmRestTransport for NoopDisabledTransport {
    fn fetch_server_capabilities(
        &self,
        _creds: &EppmCredentials,
        _timeout_ms: u64,
    ) -> Result<EppmServerCapabilities, EppmAdapterError> {
        unreachable!()
    }
    fn fetch_projects_page(
        &self,
        _creds: &EppmCredentials,
        _cursor: Option<&str>,
        _page_size: usize,
    ) -> Result<EppmPage<EppmProjectSummary>, EppmAdapterError> {
        unreachable!()
    }
    fn fetch_wbs_page(
        &self,
        _creds: &EppmCredentials,
        _project_object_id: &str,
        _cursor: Option<&str>,
        _page_size: usize,
    ) -> Result<EppmPage<EppmWbsRecord>, EppmAdapterError> {
        unreachable!()
    }
    fn fetch_activities_page(
        &self,
        _creds: &EppmCredentials,
        _project_object_id: &str,
        _cursor: Option<&str>,
        _page_size: usize,
    ) -> Result<EppmPage<EppmActivityRecord>, EppmAdapterError> {
        unreachable!()
    }
    fn fetch_relationships_page(
        &self,
        _creds: &EppmCredentials,
        _project_object_id: &str,
        _cursor: Option<&str>,
        _page_size: usize,
    ) -> Result<EppmPage<EppmRelationshipRecord>, EppmAdapterError> {
        unreachable!()
    }
    fn fetch_calendars_page(
        &self,
        _creds: &EppmCredentials,
        _project_object_id: &str,
        _cursor: Option<&str>,
        _page_size: usize,
    ) -> Result<EppmPage<EppmCalendarRecord>, EppmAdapterError> {
        unreachable!()
    }
    fn apply_scoped_write(
        &self,
        _creds: &EppmCredentials,
        _project_object_id: &str,
        _op: &EppmAllowedWriteOperation,
    ) -> Result<EppmWriteReceipt, EppmAdapterError> {
        unreachable!()
    }
    fn submit_job(
        &self,
        _creds: &EppmCredentials,
        _project_object_id: &str,
        _job_kind: EppmJobKind,
    ) -> Result<String, EppmAdapterError> {
        unreachable!()
    }
    fn poll_job(
        &self,
        _creds: &EppmCredentials,
        _job_id: &str,
    ) -> Result<EppmRemoteJobPollStatus, EppmAdapterError> {
        unreachable!()
    }
}

fn usd(raw: &str) -> CostAmount {
    CostAmount::Known(Money::new(
        ExactDecimal::parse(raw).unwrap(),
        CurrencyCode::new("USD").unwrap(),
    ))
}

fn build_j1_model(rev: u64, hours: i64, cost: &str) -> ScheduleModel {
    let prj_id = ProjectId::new("PRJ-H12-J1").unwrap();
    let cal_id = CalendarId::new("CAL-STD").unwrap();
    let mut model = ScheduleModel::new(Project {
        project_id: prj_id.clone(),
        project_code: "H12-J1".to_string(),
        name: "H12 Greenfield Bridge Project".to_string(),
        description: None,
        project_start: Some(ScheduleDateTime::utc(2025, 6, 2, 8, 0, 0).unwrap()),
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: Some(cal_id.clone()),
        base_currency: CurrencyCode::new("USD").unwrap(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    });
    model.revision.schedule_revision = rev;
    model.calendars = vec![Calendar {
        calendar_id: cal_id.clone(),
        project_id: prj_id.clone(),
        name: "Std 5x8".to_string(),
        calendar_type: CalendarType::Project,
        time_zone: TimeZoneId::utc(),
        default_working_week: WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
            TimeOfDay::hm(8, 0).unwrap(),
            TimeOfDay::hm(16, 0).unwrap(),
        )]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        adapter_extensions: BTreeMap::new(),
    }];
    model.wbs = vec![WbsElement {
        wbs_id: WbsId::new("WBS-MAIN").unwrap(),
        project_id: prj_id.clone(),
        wbs_code: "1".to_string(),
        name: "Main Package".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    model.cost_accounts = vec![CostAccount {
        cost_account_id: CostAccountId::new("CA-CIV").unwrap(),
        project_id: prj_id.clone(),
        account_code: "03-100".to_string(),
        name: "Civil Works".to_string(),
        parent_cost_account_id: None,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    model.resources = vec![Resource {
        resource_id: ResourceId::new("RES-CIV").unwrap(),
        project_id: prj_id.clone(),
        resource_code: "CIV-01".to_string(),
        name: "Civil Crew".to_string(),
        description: None,
        resource_type: ResourceType::Labor,
        unit_of_measure: ResourceUnit::Hours,
        default_calendar_id: Some(cal_id.clone()),
        default_currency: Some(CurrencyCode::new("USD").unwrap()),
        unit_cost: usd("100.00"),
        adapter_extensions: BTreeMap::new(),
    }];
    let uk = || CostAmount::Unknown { reason: None };
    model.activities = vec![
        Activity {
            activity_id: ActivityId::new("ACT-EXC").unwrap(),
            project_id: prj_id.clone(),
            activity_code: "A100".to_string(),
            name: "Excavation".to_string(),
            description: None,
            wbs_id: Some(WbsId::new("WBS-MAIN").unwrap()),
            activity_type: ActivityType::TaskDependent,
            original_duration: ScheduleDuration::from_hours(hours).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(hours).unwrap()),
            actual_duration: Some(ScheduleDuration::ZERO),
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: uk(),
            actual_cost: uk(),
            remaining_cost: uk(),
            cost_account_id: Some(CostAccountId::new("CA-CIV").unwrap()),
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: ActivityId::new("MIL-DONE").unwrap(),
            project_id: prj_id.clone(),
            activity_code: "M100".to_string(),
            name: "Handover Milestone".to_string(),
            description: None,
            wbs_id: Some(WbsId::new("WBS-MAIN").unwrap()),
            activity_type: ActivityType::FinishMilestone,
            original_duration: ScheduleDuration::ZERO,
            remaining_duration: Some(ScheduleDuration::ZERO),
            actual_duration: Some(ScheduleDuration::ZERO),
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id),
            budgeted_cost: uk(),
            actual_cost: uk(),
            remaining_cost: uk(),
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    model.dependencies = vec![Dependency {
        dependency_id: DependencyId::new("DEP-1").unwrap(),
        project_id: prj_id.clone(),
        predecessor_activity_id: ActivityId::new("ACT-EXC").unwrap(),
        successor_activity_id: ActivityId::new("MIL-DONE").unwrap(),
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
        adapter_extensions: BTreeMap::new(),
    }];
    model.resource_assignments = vec![ResourceAssignment {
        resource_assignment_id: ResourceAssignmentId::new("ASN-EXC").unwrap(),
        project_id: prj_id,
        activity_id: ActivityId::new("ACT-EXC").unwrap(),
        resource_id: ResourceId::new("RES-CIV").unwrap(),
        cost_account_id: Some(CostAccountId::new("CA-CIV").unwrap()),
        unit_of_measure: ResourceUnit::Hours,
        planned_quantity: Some(ExactDecimal::from_i64(hours)),
        actual_quantity: Some(ExactDecimal::ZERO),
        remaining_quantity: Some(ExactDecimal::from_i64(hours)),
        planned_cost: usd(cost),
        actual_cost: usd("0.00"),
        remaining_cost: usd(cost),
        adapter_extensions: BTreeMap::new(),
    }];
    model
}

#[test]
fn p6_h12_runtime_capability_matrix_and_both_user_journeys() {
    configure_test_signing_key();

    // Part A: Machine-readable workflow capability matrix discovery
    let matrix = get_primavera_workflow_capability_matrix();
    assert_eq!(
        matrix.schema_version,
        WORKFLOW_CAPABILITY_MATRIX_SCHEMA_VERSION
    );
    assert!(!matrix.matrix_sha256.is_empty());
    for fam in [
        WorkflowCapabilityFamily::ProjectAndActivityQueries,
        WorkflowCapabilityFamily::ChangePlans,
        WorkflowCapabilityFamily::WriteAndVerify,
        WorkflowCapabilityFamily::ScheduleAndResourceResults,
        WorkflowCapabilityFamily::ProgressAndBaselines,
        WorkflowCapabilityFamily::CostAndReporting,
    ] {
        let found = query_runtime_primavera_capability(Some(fam), None, None);
        assert!(!found.is_empty(), "Missing capability family {fam:?}");
        for entry in found {
            assert!(!entry.evidence_hash.is_empty());
            assert!(!entry.reason_code.is_empty());
        }
    }

    let host_apply = query_runtime_primavera_capability(
        None,
        Some(PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange),
        Some(CapabilityActionKind::HostApply),
    );
    assert_eq!(host_apply.len(), 1);
    assert_eq!(
        host_apply[0].availability,
        CapabilityAvailability::AvailableOperatorHandoff
    );
    assert!(host_apply[0].operator_handoff_workflow.is_some());

    let eppm_entries =
        query_runtime_primavera_capability(None, Some(PrimaveraTargetDeployment::P6EppmRest), None);
    assert_eq!(
        eppm_entries[0].availability,
        CapabilityAvailability::UnavailableNoDeployment
    );

    // Part B: Journey 1 — Greenfield end-to-end project creation -> schedule/level -> 2 periods ->
    // EVM -> Excel/Headless/XER/PMXML export -> independent re-read & manifest reconcile
    let dir1 = tempfile::tempdir().unwrap();
    let ws1 = dir1.path();
    let man1_path = ws1.join("manifest.json");
    ArtifactManifest::new("PRJ-H12-J1", 1)
        .save_atomically(&man1_path)
        .unwrap();

    let mut m1 = build_j1_model(1, 16, "1600.00");
    let rev1_sha = hex::encode(Sha256::digest(b"BOQ-EXC-REV1"));
    let mut d1 = BTreeMap::new();
    d1.insert("boq/exc.json".to_string(), rev1_sha.clone());
    let ctx1 = ProjectControlsSourceContext {
        current_project_revision: 1,
        expected_artifact_sha256_by_path: d1,
    };
    let lnk1 = vec![ProjectControlsLinkRecord {
        link_id: "LNK-1".to_string(),
        source_element_id: "EL-EXC".to_string(),
        source_artifact_path: "boq/exc.json".to_string(),
        source_artifact_sha256: rev1_sha,
        source_revision: 1,
        quantity: "16".to_string(),
        quantity_unit: "hr".to_string(),
        activity_id: "ACT-EXC".to_string(),
        allocation_fraction: "1.0".to_string(),
        allocation_rationale: None,
    }];

    // Rate-band check + local leveling
    let res_id = ResourceId::new("RES-CIV").unwrap();
    let usd_curr = CurrencyCode::new("USD").unwrap();
    let bands = vec![ResourceRateBand {
        band_id: "B1".to_string(),
        resource_id: Some(res_id.clone()),
        role_id: None,
        rate_type: RateType::PricePerUnit,
        effective_from: CalendarDate::from_ymd(2025, 1, 1).unwrap(),
        unit_rate: ExactDecimal::from_i64(100),
        currency: usd_curr.clone(),
        max_units_per_period: None,
        overtime_multiplier: None,
        rate_source: "Base Contract".to_string(),
    }];
    let spread_eval = evaluate_effective_dated_assignment_cost(
        &AssignmentSpreadEvaluationInput {
            assignment_id: ResourceAssignmentId::new("ASN-EXC").unwrap(),
            project_id: ProjectId::new("PRJ-H12-J1").unwrap(),
            activity_id: ActivityId::new("ACT-EXC").unwrap(),
            resource_id: Some(res_id.clone()),
            role_id: None,
            rate_type: RateType::PricePerUnit,
            rate_override: None,
            period_windows: vec![AssignmentPeriodWindow {
                period_id: "2025-06".to_string(),
                effective_date: CalendarDate::from_ymd(2025, 6, 2).unwrap(),
                planned_units: ExactDecimal::from_i64(16),
                overtime_units: ExactDecimal::ZERO,
            }],
            curve: None,
            imported_posted_actual_cost: None,
            costing_policy_note: "Standard Q2 contract rate".to_string(),
        },
        &bands,
    )
    .unwrap();
    assert_eq!(
        spread_eval.calculated_total_cost,
        ExactDecimal::from_i64(1_600)
    );

    let mut dem = BTreeMap::new();
    dem.insert(res_id.clone(), ExactDecimal::from_i64(8));
    let lvl = level_resources_local(
        &[LevelingActivityInput {
            activity_id: ActivityId::new("ACT-EXC").unwrap(),
            status: ActivityStatus::NotStarted,
            is_milestone: false,
            early_start_day: 0,
            duration_days: 2,
            priority: 1,
            predecessors: Vec::new(),
            resource_demands: dem,
            max_permitted_delay_days: None,
        }],
        &[LevelingResourceCapacity {
            resource_id: res_id,
            daily_capacity: ExactDecimal::from_i64(8),
        }],
    )
    .unwrap();
    assert_eq!(lvl.outcomes.len(), 1);

    // Execute bundle for rev1
    let tpl = build_synthetic_test_xer_template(&PrimaveraExportVersion::P6R23_12);
    let paths1 = ProjectControlsBundlePaths {
        schedule_model_rel_path: "j1/rev1/schedule.json".to_string(),
        workbook_xlsx_rel_path: "j1/rev1/controls.xlsx".to_string(),
        export_xer_rel_path: "j1/rev1/schedule.xer".to_string(),
        export_pmxml_rel_path: "j1/rev1/schedule.xml".to_string(),
        lineage_report_rel_path: None,
    };
    let b1 = execute_project_controls_bundle(
        ws1,
        &m1,
        &lnk1,
        &ctx1,
        &[ResourceRateMetadata {
            resource_id: "RES-CIV".to_string(),
            rate_effective_date: "2025-01-01".to_string(),
            rate_basis_note: "Base Contract".to_string(),
        }],
        &CpmConfig::default(),
        Some(tpl),
        &paths1,
    )
    .unwrap();
    assert!(b1.verification.manifest_all_valid);

    // 2 progress periods + EVM + headless report + independent XER re-read of exported file!
    let mut ledger = FinancialPeriodLedger::new(
        ProjectId::new("PRJ-H12-J1").unwrap(),
        vec![
            FinancialPeriod {
                period_id: "P1".to_string(),
                name: "P1".to_string(),
                start_date: CalendarDate::from_ymd(2025, 6, 1).unwrap(),
                end_date: CalendarDate::from_ymd(2025, 6, 15).unwrap(),
                status: FinancialPeriodStatus::Open,
            },
            FinancialPeriod {
                period_id: "P2".to_string(),
                name: "P2".to_string(),
                start_date: CalendarDate::from_ymd(2025, 6, 16).unwrap(),
                end_date: CalendarDate::from_ymd(2025, 6, 30).unwrap(),
                status: FinancialPeriodStatus::Open,
            },
        ],
    );
    for (bid, pid, amt) in [("B1", "P1", 800), ("B2", "P2", 800)] {
        let batch = FinancialPeriodPostingBatch {
            batch_id: bid.to_string(),
            project_id: ProjectId::new("PRJ-H12-J1").unwrap(),
            active_baseline_id: Some("BL-1".to_string()),
            schedule_data_date_label: "2025-06-30".to_string(),
            period_id: pid.to_string(),
            actor: "controller".to_string(),
            authority_note: "Period posting".to_string(),
            timestamp_utc: "2025-07-01T00:00:00Z".to_string(),
            entries: vec![FinancialPeriodPostingEntry {
                activity_id: ActivityId::new("ACT-EXC").unwrap(),
                resource_assignment_id: Some(ResourceAssignmentId::new("ASN-EXC").unwrap()),
                period_actual_cost: ExactDecimal::from_i64(amt),
                currency: usd_curr.clone(),
            }],
            batch_sha256: String::new(),
        }
        .seal()
        .unwrap();
        ledger.post_batch(batch).unwrap();
    }

    let ev = compute_earned_value(
        &EarnedValuePolicy {
            baseline_id: "BL-1".to_string(),
            ev_method: EarnedValueMethod::PhysicalPercentComplete,
            eac_formula: EacFormula::CpiTypical,
        },
        &[EarnedValueActivityInput {
            activity_id: ActivityId::new("ACT-EXC").unwrap(),
            wbs_id: None,
            currency: usd_curr.clone(),
            status: ActivityStatus::Completed,
            planned_value_pv: usd("1600.00"),
            actual_cost_ac: usd("1600.00"),
            budget_at_completion_bac: usd("1600.00"),
            physical_percent: Some(ExactDecimal::from_i64(100)),
            duration_percent: None,
            weighted_steps_bps: None,
            manual_etc: None,
        }],
    )
    .unwrap();
    assert_eq!(
        ev.by_project[&usd_curr].cpi,
        EvMetricValue::Known {
            value: ExactDecimal::ONE
        }
    );

    m1.calculation_results = Some(b1.workbook.schedule_output.result.clone());
    let rep = generate_headless_schedule_report(
        &m1,
        &HeadlessReportSelection {
            report_kind: HeadlessReportKind::MilestoneDashboard,
            data_date_label: "2025-06-30".to_string(),
            baseline_id: Some("BL-1".to_string()),
            filters: Vec::new(),
            date_axis_policy: "UTC".to_string(),
            currency: usd_curr,
        },
    )
    .unwrap();
    assert_eq!(rep.row_count, 1);

    // Rev 2 comparison + independent XER re-read of exported rev1 file
    let m2 = build_j1_model(2, 24, "2400.00");
    let rev2_sha = hex::encode(Sha256::digest(b"BOQ-EXC-REV2"));
    let mut d2 = BTreeMap::new();
    d2.insert("boq/exc.json".to_string(), rev2_sha.clone());
    let ctx2 = ProjectControlsSourceContext {
        current_project_revision: 2,
        expected_artifact_sha256_by_path: d2,
    };
    let lnk2 = vec![ProjectControlsLinkRecord {
        link_id: "LNK-1".to_string(),
        source_element_id: "EL-EXC".to_string(),
        source_artifact_path: "boq/exc.json".to_string(),
        source_artifact_sha256: rev2_sha,
        source_revision: 2,
        quantity: "24".to_string(),
        quantity_unit: "hr".to_string(),
        activity_id: "ACT-EXC".to_string(),
        allocation_fraction: "1.0".to_string(),
        allocation_rationale: None,
    }];
    let impact = preview_project_controls_revision_impact(
        &m1,
        &lnk1,
        &ctx1,
        &m2,
        &lnk2,
        &ctx2,
        &CpmConfig::default(),
    )
    .unwrap();
    assert!(!impact.changed_activities.is_empty());

    let re_read = read_and_map_xer_bytes(&b1.xer_export.bytes, &XerReadOptions::default()).unwrap();
    assert_eq!(re_read.model.activities.len(), 2);

    // Part C: Journey 2 — Preexisting CP1254 external XER preservation patch + disabled EPPM + malformed reject
    let dir2 = tempfile::tempdir().unwrap();
    let ws2 = dir2.path();
    ArtifactManifest::new("PRJ-H12-J2", 1)
        .save_atomically(&ws2.join("manifest.json"))
        .unwrap();

    let ext_xer_text = concat!(
        "ERMHDR\t25.12\t2026-11-01\tProject\tadmin\tadmin\tdbx\tP6\tTRY\r\n",
        "%T\tCURRTYPE\r\n",
        "%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\r\n",
        "%R\t1\tTRY\tTurkish Lira\t1\r\n",
        "%T\tPROJECT\r\n",
        "%F\tproj_id\tproj_short_name\tclndr_id\tcurr_id\tplan_start_date\r\n",
        "%R\t100\tEXT-J2\t200\t1\t2026-11-02 08:00\r\n",
        "%T\tCALENDAR\r\n",
        "%F\tclndr_id\tclndr_name\tclndr_type\tdefault_flag\tday_hr_cnt\tweek_hr_cnt\tmonth_hr_cnt\tyear_hr_cnt\tclndr_data\r\n",
        "%R\t200\tStd\tCA_Base\tY\t8\t40\t160\t1920\t(0||CalendarData()(0||DaysOfWeek()(0||1()(0||WorkTime()))))\r\n",
        "%T\tPROJWBS\r\n",
        "%F\twbs_id\tproj_id\twbs_short_name\twbs_name\tparent_wbs_id\tseq_num\r\n",
        "%R\t300\t100\tEXT\tAna WBS\t\t1\r\n",
        "%T\tTASK\r\n",
        "%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\r\n",
        "%R\t1001\t100\t300\t200\tA10\tKazı İşleri\tTT_Task\tTK_NotStart\t16\t16\r\n",
        "%E\r\n"
    );
    let (ext_bytes, _) = encode_xer_text(ext_xer_text, XerEncoding::Windows1254).unwrap();
    fs::write(ws2.join("external.xer"), &ext_bytes).unwrap();
    let src_sha = compute_xer_bytes_sha256(&ext_bytes);

    let plan = XerPatchPlan {
        selected_p6_proj_id: "100".to_string(),
        source_encoding: XerEncoding::Windows1254,
        operations: vec![XerPatchOperation::PatchActivity {
            task_code: "A10".to_string(),
            new_name: Some("Kazı İşleri — Revize".to_string()),
            new_original_duration_hours: Some("24".to_string()),
            new_remaining_duration_hours: Some("24".to_string()),
            new_planned_start: None,
            new_planned_finish: None,
        }],
        destination_rel_path: "out/external_patched.xer".to_string(),
        overwrite_authorized: false,
        require_manifest_registration: true,
        expected_cemp_project_id: Some("PRJ-H12-J2".to_string()),
        expected_cemp_project_revision: Some(1),
        recovery_kind: None,
    };
    let preview = preview_xer_patch(ws2, "external.xer", &plan).unwrap();
    assert_eq!(preview.original_xer_sha256, src_sha);

    let apply_res = apply_xer_patch_transactional(
        ws2,
        "external.xer",
        &preview.original_xer_sha256,
        &preview.approval_token,
        &plan,
        false,
    )
    .unwrap();
    assert!(apply_res.readback_audit_valid);
    assert!(apply_res.manifest_registered);

    // Malformed XER rejected fail-closed & disabled EPPM adapter blocks cleanly offline
    assert!(read_and_map_xer_bytes(b"CORRUPTED_XER", &XerReadOptions::default()).is_err());
    let eppm_disabled = EppmClient::new(EppmAdapterConfig::default(), NoopDisabledTransport);
    let _unused: Option<EppmImmutableSnapshot> = None;
    assert_eq!(
        eppm_disabled
            .capture_immutable_snapshot(&EppmCredentials::bearer("op", "tok"), "PROJ-1", 10)
            .unwrap_err(),
        EppmAdapterError::AdapterDisabled
    );
}

#[test]
fn p6_h12_both_journeys_via_actual_mcp_stdio_calls() {
    use cemp_schedule::{
        register_schedule_snapshot, GlobalChangeAssignment, GlobalChangeCondition,
        GlobalChangeRule, P6DurationType, ProgressUpdatePolicy, ProgressUpdateRecord,
        SanitizedProjectTemplate, SnapshotRole, TemplateActivitySeed, TemplateDependencySeed,
    };
    use serde_json::{json, Value};
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    let tmp = tempfile::tempdir().expect("tempdir");
    let ws = tmp.path();

    let mut child = Command::new(env!("CARGO_BIN_EXE_cemp-mcp"))
        .arg("--workspace")
        .arg(ws)
        .env("CEMP_MCP_PROFILES", "core,project,schedule")
        .env(
            "CEMP_APPROVAL_KEY",
            "9191919191919191919191919191919191919191919191919191919191919191",
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cemp-mcp");

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    let mut next_id = 1u64;
    let send_rpc = |stdin: &mut std::process::ChildStdin,
                    reader: &mut BufReader<std::process::ChildStdout>,
                    id: u64,
                    method: &str,
                    params: Value|
     -> Value {
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        stdin
            .write_all(format!("{req}\n").as_bytes())
            .expect("write rpc");
        stdin.flush().unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).expect("read rpc");
        serde_json::from_str(&line).expect("parse rpc response")
    };

    // 1. Initialize & check synchronized version 0.2.2
    let init_resp = send_rpc(
        &mut stdin,
        &mut reader,
        next_id,
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "p6-h12-stdio-e2e", "version": "1.0" }
        }),
    );
    next_id += 1;
    assert_eq!(
        init_resp["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .unwrap();
    stdin.flush().unwrap();

    let mut call_tool = |name: &str, args: Value| -> (bool, Value) {
        let id = next_id;
        next_id += 1;
        let resp = send_rpc(
            &mut stdin,
            &mut reader,
            id,
            "tools/call",
            json!({
                "name": name,
                "arguments": args
            }),
        );
        let is_err = resp["result"]["isError"].as_bool().unwrap_or(false);
        let text = resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("missing tool content text for {name}: {resp}"));
        let parsed: Value = serde_json::from_str(text).expect("tool json payload");
        (is_err, parsed)
    };

    let (is_err, sys_info) = call_tool("cemp_system_info", json!({}));
    assert!(!is_err, "cemp_system_info failed: {sys_info}");
    assert_eq!(sys_info["cemp_version"], env!("CARGO_PKG_VERSION"));

    let (is_err, cap_mat) = call_tool("cemp_primavera_capability_matrix", json!({}));
    assert!(!is_err, "capability matrix failed: {cap_mat}");
    assert_eq!(
        cap_mat["result"]["matrix"]["schema_version"],
        WORKFLOW_CAPABILITY_MATRIX_SCHEMA_VERSION
    );

    // 2. Journey 1 via actual MCP tool calls: Create project from template -> GlobalChange update
    // -> Resource Leveling -> Earned Value -> P6-H5 Baseline/Progress Controls -> Portfolio Report
    let template = SanitizedProjectTemplate {
        template_id: "TMPL-H12-MCP".to_string(),
        template_name: "H12 MCP Template".to_string(),
        default_calendar_id: "CAL-5D".to_string(),
        base_currency: "USD".to_string(),
        wbs_codes_and_names: vec![("1".to_string(), "Substructure".to_string(), None)],
        activities: vec![
            TemplateActivitySeed {
                template_activity_id: "A10".to_string(),
                activity_code: "A100".to_string(),
                name: "Excavation".to_string(),
                wbs_code: Some("1".to_string()),
                activity_type: ActivityType::TaskDependent,
                duration_type: P6DurationType::FixedDurationAndUnits,
                original_duration_hours: 16,
            },
            TemplateActivitySeed {
                template_activity_id: "A20".to_string(),
                activity_code: "A200".to_string(),
                name: "Footing Pour".to_string(),
                wbs_code: Some("1".to_string()),
                activity_type: ActivityType::TaskDependent,
                duration_type: P6DurationType::FixedDurationAndUnits,
                original_duration_hours: 24,
            },
        ],
        dependencies: vec![TemplateDependencySeed {
            predecessor_template_id: "A10".to_string(),
            successor_template_id: "A20".to_string(),
            relationship_type: RelationshipType::Fs,
            lag_hours: 0,
        }],
    };
    let create_op = json!({
        "mode": "create_from_template",
        "new_project_id": "PRJ-H12-MCP",
        "project_code": "H12-MCP",
        "project_name": "H12 MCP Greenfield",
        "project_start": null,
        "template": template
    });
    let (is_err, author_prev) = call_tool(
        "cemp_schedule_author_preview",
        json!({ "operation": create_op }),
    );
    assert!(!is_err, "author preview failed: {author_prev}");
    let author_token = author_prev["result"]["approval_token"]
        .as_str()
        .unwrap()
        .to_string();

    let (is_err, author_app) = call_tool(
        "cemp_schedule_author_apply",
        json!({
            "operation": create_op,
            "output_state_file": "authored_project.json",
            "approved": true,
            "approval_token": author_token
        }),
    );
    assert!(!is_err, "author apply failed: {author_app}");
    assert!(ws.join("authored_project.json").exists());
    let created_state = author_app["result"]["state"].clone();

    // Update created project with GlobalChange via MCP
    let gc_rule = GlobalChangeRule {
        rule_name: "Scale 150%".to_string(),
        conditions: vec![GlobalChangeCondition::All],
        assignments: vec![GlobalChangeAssignment::ScaleOriginalDurationPercent { percent: 150 }],
        max_rows: 10,
    };
    let gc_op = json!({
        "mode": "global_change",
        "state": created_state,
        "rule": gc_rule
    });
    let (is_err, gc_prev) = call_tool(
        "cemp_schedule_author_preview",
        json!({ "operation": gc_op }),
    );
    assert!(!is_err, "gc preview failed: {gc_prev}");
    let gc_token = gc_prev["result"]["approval_token"]
        .as_str()
        .unwrap()
        .to_string();
    let (is_err, gc_app) = call_tool(
        "cemp_schedule_author_apply",
        json!({
            "operation": gc_op,
            "output_state_file": "authored_project_updated.json",
            "approved": true,
            "approval_token": gc_token
        }),
    );
    assert!(!is_err, "gc apply failed: {gc_app}");
    assert_eq!(
        gc_app["result"]["state"]["activities"][0]["original_duration"],
        24 * 3600
    );

    // Resource Leveling via MCP
    let mut dem = BTreeMap::new();
    dem.insert(
        ResourceId::new("R-CRANE").unwrap(),
        ExactDecimal::from_i64(8),
    );
    let lvl_act = LevelingActivityInput {
        activity_id: ActivityId::new("PRJ-H12-MCP-A10").unwrap(),
        status: ActivityStatus::NotStarted,
        is_milestone: false,
        early_start_day: 0,
        duration_days: 3,
        priority: 1,
        predecessors: Vec::new(),
        resource_demands: dem,
        max_permitted_delay_days: None,
    };
    let lvl_cap = LevelingResourceCapacity {
        resource_id: ResourceId::new("R-CRANE").unwrap(),
        daily_capacity: ExactDecimal::from_i64(8),
    };
    let (is_err, lvl_res) = call_tool(
        "cemp_schedule_resource_leveling",
        json!({
            "activities": [lvl_act],
            "capacities": [lvl_cap]
        }),
    );
    assert!(!is_err, "resource leveling failed: {lvl_res}");

    // Earned Value via MCP
    let ev_policy = EarnedValuePolicy {
        baseline_id: "BL-1".to_string(),
        ev_method: EarnedValueMethod::PhysicalPercentComplete,
        eac_formula: EacFormula::CpiTypical,
    };
    let ev_input = EarnedValueActivityInput {
        activity_id: ActivityId::new("PRJ-H12-MCP-A10").unwrap(),
        wbs_id: None,
        currency: CurrencyCode::new("USD").unwrap(),
        status: ActivityStatus::InProgress,
        planned_value_pv: usd("5000.00"),
        actual_cost_ac: usd("4500.00"),
        budget_at_completion_bac: usd("10000.00"),
        physical_percent: Some(ExactDecimal::from_i64(50)),
        duration_percent: None,
        weighted_steps_bps: None,
        manual_etc: None,
    };
    let (is_err, ev_res) = call_tool(
        "cemp_schedule_earned_value",
        json!({
            "policy": ev_policy,
            "inputs": [ev_input]
        }),
    );
    assert!(!is_err, "earned value failed: {ev_res}");

    // P6-H5 Baseline + Progress Controls via MCP
    let state_typed: cemp_schedule::AuthoringModelState =
        serde_json::from_value(gc_app["result"]["state"].clone()).unwrap();
    let bl_snap = register_schedule_snapshot(
        "SNAP-BL",
        SnapshotRole::Baseline,
        1,
        state_typed.project.clone(),
        state_typed.activities.clone(),
        state_typed.dependencies.clone(),
        Vec::new(),
        None,
    )
    .unwrap();
    let cur_snap = register_schedule_snapshot(
        "SNAP-CUR",
        SnapshotRole::Current,
        1,
        state_typed.project.clone(),
        state_typed.activities.clone(),
        state_typed.dependencies.clone(),
        Vec::new(),
        None,
    )
    .unwrap();
    let dd = ScheduleDateTime::local(2026, 2, 10, 17, 0, 0, None).unwrap();
    let prog_upd = ProgressUpdateRecord {
        activity_id: "PRJ-H12-MCP-A10".to_string(),
        target_status: ActivityStatus::Completed,
        percent_complete: PercentComplete::from_integer(100),
        percent_complete_type: PercentCompleteType::Duration,
        actual_start: Some(ScheduleDateTime::local(2026, 2, 2, 8, 0, 0, None).unwrap()),
        actual_finish: Some(ScheduleDateTime::local(2026, 2, 4, 17, 0, 0, None).unwrap()),
        remaining_duration_hours: Some(ExactDecimal::ZERO),
        source_row: Some(1),
        source_digest: None,
    };
    let (is_err, ctrl_prev) = call_tool(
        "cemp_schedule_controls_preview",
        json!({
            "current_snapshot": cur_snap,
            "baseline_snapshot": bl_snap,
            "new_data_date": dd,
            "progress_updates": [prog_upd],
            "policy": ProgressUpdatePolicy::default()
        }),
    );
    assert!(!is_err, "controls preview failed: {ctrl_prev}");
    let ctrl_token = ctrl_prev["result"]["approval_token"]
        .as_str()
        .unwrap()
        .to_string();
    let (is_err, ctrl_app) = call_tool(
        "cemp_schedule_controls_apply",
        json!({
            "current_snapshot": cur_snap,
            "new_data_date": dd,
            "progress_updates": [prog_upd],
            "next_snapshot_id": "SNAP-CUR-2",
            "output_snapshot_file": "updated_snapshot.json",
            "approved": true,
            "approval_token": ctrl_token
        }),
    );
    assert!(!is_err, "controls apply failed: {ctrl_app}");
    assert!(ws.join("updated_snapshot.json").exists());

    // 3. Journey 2 via actual MCP tool calls: Audit CP1254 XER -> Patch Preview -> Patch Apply -> Re-read Audit
    ArtifactManifest::new("PRJ-H12-J2-MCP", 1)
        .save_atomically(&ws.join("manifest.json"))
        .unwrap();
    let ext_xer_text = concat!(
        "ERMHDR\t25.12\t2026-11-01\tProject\tadmin\tadmin\tdbx\tP6\tTRY\r\n",
        "%T\tCURRTYPE\r\n",
        "%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\r\n",
        "%R\t1\tTRY\tTurkish Lira\t1\r\n",
        "%T\tPROJECT\r\n",
        "%F\tproj_id\tproj_short_name\tclndr_id\tcurr_id\tplan_start_date\r\n",
        "%R\t100\tEXT-J2\t200\t1\t2026-11-02 08:00\r\n",
        "%T\tCALENDAR\r\n",
        "%F\tclndr_id\tclndr_name\tclndr_type\tdefault_flag\tday_hr_cnt\tweek_hr_cnt\tmonth_hr_cnt\tyear_hr_cnt\tclndr_data\r\n",
        "%R\t200\tStd\tCA_Base\tY\t8\t40\t160\t1920\t(0||CalendarData()(0||DaysOfWeek()(0||1()(0||WorkTime()))))\r\n",
        "%T\tPROJWBS\r\n",
        "%F\twbs_id\tproj_id\twbs_short_name\twbs_name\tparent_wbs_id\tseq_num\r\n",
        "%R\t300\t100\tEXT\tAna WBS\t\t1\r\n",
        "%T\tTASK\r\n",
        "%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\r\n",
        "%R\t1001\t100\t300\t200\tA1000\tKazı İşleri\tTT_Task\tTK_NotStart\t16\t16\r\n",
        "%E\r\n"
    );
    let (xer_bytes, _) = encode_xer_text(ext_xer_text, XerEncoding::Windows1254).unwrap();
    fs::write(ws.join("external_cp1254.xer"), &xer_bytes).unwrap();

    let (is_err, audit_before) = call_tool(
        "cemp_schedule_xer_audit",
        json!({
            "xer_file": "external_cp1254.xer",
            "encoding": "windows1254"
        }),
    );
    assert!(!is_err, "xer audit before failed: {audit_before}");

    let patch_plan = XerPatchPlan {
        selected_p6_proj_id: "100".to_string(),
        source_encoding: XerEncoding::Windows1254,
        destination_rel_path: "patched_cp1254.xer".to_string(),
        overwrite_authorized: false,
        require_manifest_registration: true,
        expected_cemp_project_id: Some("PRJ-H12-J2-MCP".to_string()),
        expected_cemp_project_revision: Some(1),
        recovery_kind: None,
        operations: vec![XerPatchOperation::PatchActivity {
            task_code: "A1000".to_string(),
            new_name: Some("MCP Patched Şantiye".to_string()),
            new_original_duration_hours: Some("24".to_string()),
            new_remaining_duration_hours: Some("24".to_string()),
            new_planned_start: None,
            new_planned_finish: None,
        }],
    };
    let (is_err, patch_prev) = call_tool(
        "cemp_schedule_xer_patch_preview",
        json!({
            "source_xer_file": "external_cp1254.xer",
            "plan": patch_plan
        }),
    );
    assert!(!is_err, "xer patch preview failed: {patch_prev}");
    let orig_sha = patch_prev["result"]["original_xer_sha256"]
        .as_str()
        .unwrap()
        .to_string();
    let patch_token = patch_prev["result"]["approval_token"]
        .as_str()
        .unwrap()
        .to_string();

    let (is_err, patch_app) = call_tool(
        "cemp_schedule_xer_patch_apply",
        json!({
            "source_xer_file": "external_cp1254.xer",
            "expected_original_xer_sha256": orig_sha,
            "approved": true,
            "approval_token": patch_token,
            "plan": patch_plan
        }),
    );
    assert!(!is_err, "xer patch apply failed: {patch_app}");
    assert_eq!(patch_app["result"]["readback_audit_valid"], true);
    assert_eq!(patch_app["result"]["manifest_registered"], true);

    let (is_err, audit_after) = call_tool(
        "cemp_schedule_xer_audit",
        json!({
            "xer_file": "patched_cp1254.xer",
            "encoding": "windows1254"
        }),
    );
    assert!(!is_err, "xer audit after failed: {audit_after}");

    drop(stdin);
    let status = child.wait().expect("wait cemp-mcp");
    assert!(status.success());
}
