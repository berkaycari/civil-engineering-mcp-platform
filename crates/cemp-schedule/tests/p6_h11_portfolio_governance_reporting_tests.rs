//! P6-H11 Portfolio, Governance Registers, Reproducible Headless Reporting,
//! Document Reference Security, and Scoped Timesheet Reconciliation Tests.

use cemp_schedule::{
    build_portfolio_read_model, evaluate_portfolio_thresholds, generate_headless_schedule_report,
    reconcile_pending_timesheets, validate_work_product_document_ref, Activity, ActivityId,
    ActivityStatus, ActivityType, Calendar, CalendarId, CalendarType, CostAmount, CrossProjectLink,
    CurrencyCode, EpsNode, ExactDecimal, HeadlessReportKind, HeadlessReportSelection, ObsNode,
    PendingTimesheetEntry, PercentCompleteType, PortfolioActivitySummary, PortfolioGovernanceError,
    PortfolioProjectEntry, PortfolioProjectScope, Project, ProjectId, RelationshipType, ResourceId,
    RiskRegisterEntry, ScheduleDateTime, ScheduleDuration, ScheduleMode, ScheduleModel,
    ThresholdDefinition, ThresholdRuleKind, TimeOfDay, TimeZoneId, TimesheetApprovalStatus,
    WbsElement, WbsId, WorkProductDocumentRef, WorkingInterval, WorkingWeek,
    HEADLESS_REPORT_FORMAT_NATIVE_JSON,
};
use std::collections::{BTreeMap, BTreeSet};

fn minimal_model(project_id: &str) -> ScheduleModel {
    let prj_id = ProjectId::new(project_id).unwrap();
    let cal_id = CalendarId::new("CAL-1").unwrap();
    let mut model = ScheduleModel::new(Project {
        project_id: prj_id.clone(),
        project_code: project_id.to_string(),
        name: "Portfolio Report Subject".to_string(),
        description: None,
        project_start: Some(ScheduleDateTime::utc(2025, 5, 1, 8, 0, 0).unwrap()),
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: Some(cal_id.clone()),
        base_currency: CurrencyCode::new("USD").unwrap(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    });
    model.calendars = vec![Calendar {
        calendar_id: cal_id.clone(),
        project_id: prj_id.clone(),
        name: "Std".to_string(),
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
        wbs_id: WbsId::new("WBS-1").unwrap(),
        project_id: prj_id.clone(),
        wbs_code: "1".to_string(),
        name: "Root".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];
    model.activities = vec![
        Activity {
            activity_id: ActivityId::new("ACT-A100").unwrap(),
            project_id: prj_id.clone(),
            activity_code: "A100".to_string(),
            name: "Substructure".to_string(),
            description: None,
            wbs_id: Some(WbsId::new("WBS-1").unwrap()),
            activity_type: ActivityType::TaskDependent,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: None,
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Unknown { reason: None },
            remaining_cost: CostAmount::Unknown { reason: None },
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: ActivityId::new("MIL-END").unwrap(),
            project_id: prj_id,
            activity_code: "M900".to_string(),
            name: "Completion Milestone".to_string(),
            description: None,
            wbs_id: Some(WbsId::new("WBS-1").unwrap()),
            activity_type: ActivityType::FinishMilestone,
            original_duration: ScheduleDuration::ZERO,
            remaining_duration: Some(ScheduleDuration::ZERO),
            actual_duration: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: None,
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id),
            budgeted_cost: CostAmount::Unknown { reason: None },
            actual_cost: CostAmount::Unknown { reason: None },
            remaining_cost: CostAmount::Unknown { reason: None },
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    model
}

#[test]
fn p6_h11_two_project_portfolio_thresholds_risks_docs_headless_reports_and_timesheets() {
    let prj_a = ProjectId::new("PRJ-PORT-A").unwrap();
    let prj_b = ProjectId::new("PRJ-PORT-B").unwrap();
    let prj_closed = ProjectId::new("PRJ-EXT-CLOSED").unwrap();
    let res_crane = ResourceId::new("RES-CRANE").unwrap();
    let usd = CurrencyCode::new("USD").unwrap();

    let mut demands_a = BTreeMap::new();
    demands_a.insert(res_crane.clone(), ExactDecimal::from_i64(40));
    let mut demands_b = BTreeMap::new();
    demands_b.insert(res_crane.clone(), ExactDecimal::from_i64(60));

    // Notice BOTH Project A and Project B use identical visible activity_code "A100" AND identical
    // ActivityId "A100" -> PortfolioReadModel keys strictly by `(ProjectId, ActivityId)`!
    let a100 = ActivityId::new("A100").unwrap();
    let portfolio = build_portfolio_read_model(
        vec![EpsNode {
            eps_id: "EPS-CORP".to_string(),
            parent_eps_id: None,
            name: "Infrastructure Portfolio".to_string(),
        }],
        vec![
            ObsNode {
                obs_id: "OBS-CIVIL".to_string(),
                manager_name: "Civil Director".to_string(),
                parent_obs_id: None,
            },
            ObsNode {
                obs_id: "OBS-MEP".to_string(),
                manager_name: "MEP Director".to_string(),
                parent_obs_id: None,
            },
        ],
        vec![
            PortfolioProjectEntry {
                project_id: prj_a.clone(),
                project_code: "BRIDGE-A".to_string(),
                eps_id: "EPS-CORP".to_string(),
                obs_id: "OBS-CIVIL".to_string(),
                scope: PortfolioProjectScope::Accessible,
                activities: vec![PortfolioActivitySummary {
                    project_id: prj_a.clone(),
                    activity_id: a100.clone(),
                    activity_code: "A100".to_string(),
                    name: "Project A Foundation".to_string(),
                    total_float_hours: -8,
                    cost_variance_amount: ExactDecimal::from_i64(-2_500),
                    currency: usd.clone(),
                    is_milestone: false,
                }],
                shared_resource_demands: demands_a,
            },
            PortfolioProjectEntry {
                project_id: prj_b.clone(),
                project_code: "PLANT-B".to_string(),
                eps_id: "EPS-CORP".to_string(),
                obs_id: "OBS-MEP".to_string(),
                scope: PortfolioProjectScope::Accessible,
                activities: vec![PortfolioActivitySummary {
                    project_id: prj_b.clone(),
                    activity_id: a100.clone(),
                    activity_code: "A100".to_string(),
                    name: "Project B Piping".to_string(),
                    total_float_hours: 16,
                    cost_variance_amount: ExactDecimal::from_i64(500),
                    currency: usd.clone(),
                    is_milestone: false,
                }],
                shared_resource_demands: demands_b,
            },
            PortfolioProjectEntry {
                project_id: prj_closed.clone(),
                project_code: "RESTRICTED-C".to_string(),
                eps_id: "EPS-CORP".to_string(),
                obs_id: "OBS-CIVIL".to_string(),
                scope: PortfolioProjectScope::ClosedOrInaccessible {
                    external_reference: "EPPM://EXT/RESTRICTED-C#A99".to_string(),
                    coverage_note:
                        "Partner utility schedule not accessible under current OBS grant"
                            .to_string(),
                },
                activities: Vec::new(),
                shared_resource_demands: BTreeMap::new(),
            },
        ],
        vec![
            CrossProjectLink {
                link_id: "XLINK-1".to_string(),
                from_project_id: prj_a.clone(),
                from_activity_id: a100.clone(),
                to_project_id: prj_b.clone(),
                to_activity_id: a100.clone(),
                relationship_type: RelationshipType::Fs,
                lag_hours: 0,
            },
            CrossProjectLink {
                link_id: "XLINK-2".to_string(),
                from_project_id: prj_a.clone(),
                from_activity_id: a100.clone(),
                to_project_id: prj_closed.clone(),
                to_activity_id: ActivityId::new("EXT-99").unwrap(),
                relationship_type: RelationshipType::Fs,
                lag_hours: 0,
            },
        ],
    )
    .unwrap();

    // Verify no collision across identical activity IDs in different projects & shared resource sum
    assert_eq!(portfolio.scoped_activities.len(), 2);
    assert_eq!(
        portfolio.scoped_activities[&(prj_a.clone(), a100.clone())].name,
        "Project A Foundation"
    );
    assert_eq!(
        portfolio.scoped_activities[&(prj_b, a100.clone())].name,
        "Project B Piping"
    );
    assert_eq!(
        portfolio.shared_resource_demand_totals[&res_crane],
        ExactDecimal::from_i64(100)
    );
    assert_eq!(portfolio.closed_or_inaccessible_projects.len(), 1);
    assert!(!portfolio.cross_project_links[1].target_accessible);
    assert_eq!(
        portfolio.cross_project_links[1]
            .external_reference
            .as_deref(),
        Some("EPPM://EXT/RESTRICTED-C#A99")
    );

    // Thresholds -> deterministic triggered issues
    let issues = evaluate_portfolio_thresholds(
        &portfolio,
        &[
            ThresholdDefinition {
                threshold_id: "TH-TF".to_string(),
                project_id: prj_a.clone(),
                responsible_party: "Civil Director".to_string(),
                rule: ThresholdRuleKind::TotalFloatBelowHours { min_hours: 0 },
                source_revision: 3,
            },
            ThresholdDefinition {
                threshold_id: "TH-CV".to_string(),
                project_id: prj_a.clone(),
                responsible_party: "Cost Controller".to_string(),
                rule: ThresholdRuleKind::CostOverrunGreaterThan {
                    max_overrun: ExactDecimal::from_i64(1_000),
                },
                source_revision: 3,
            },
        ],
    );
    assert_eq!(issues.len(), 2);

    // Risk register + Document reference safety (traversal & role check)
    let _risk = RiskRegisterEntry {
        risk_id: "RSK-01".to_string(),
        project_id: prj_a.clone(),
        linked_activity_id: Some(a100.clone()),
        wbs_id: None,
        probability_bps: 3_500,
        cost_impact_estimate: ExactDecimal::from_i64(15_000),
        currency: usd.clone(),
        response_status: "Mitigating".to_string(),
        owner: "Civil Director".to_string(),
        source_revision: 3,
    };

    let safe_doc = WorkProductDocumentRef {
        document_id: "DOC-01".to_string(),
        project_id: prj_a.clone(),
        relative_path: "submittals/pier_rfi_01.pdf".to_string(),
        revision: 3,
        sha256: "a".repeat(64),
        required_role: "engineer".to_string(),
    };
    validate_work_product_document_ref(&safe_doc, "engineer").unwrap();
    assert!(matches!(
        validate_work_product_document_ref(&safe_doc, "viewer"),
        Err(PortfolioGovernanceError::DocumentAccessDenied { .. })
    ));
    let mut unsafe_doc = safe_doc;
    unsafe_doc.relative_path = "../../etc/passwd".to_string();
    assert!(matches!(
        validate_work_product_document_ref(&unsafe_doc, "engineer"),
        Err(PortfolioGovernanceError::UnsafeDocumentReference { .. })
    ));

    // Reproducible headless report from saved selection
    let model = minimal_model("PRJ-PORT-A");
    let sel = HeadlessReportSelection {
        report_kind: HeadlessReportKind::MilestoneDashboard,
        data_date_label: "2025-05-01".to_string(),
        baseline_id: Some("BL-1".to_string()),
        filters: vec!["type=FinishMilestone".to_string()],
        date_axis_policy: "UTC_ISO".to_string(),
        currency: usd,
    };
    let rep1 = generate_headless_schedule_report(&model, &sel).unwrap();
    let rep2 = generate_headless_schedule_report(&model, &sel).unwrap();
    assert_eq!(rep1.output_format_label, HEADLESS_REPORT_FORMAT_NATIVE_JSON);
    assert!(!rep1.native_p6_layout_preserved);
    assert_eq!(rep1.row_count, 1);
    assert_eq!(rep1.selection_sha256, rep2.selection_sha256);
    assert_eq!(rep1.output_sha256, rep2.output_sha256);

    // Pending timesheet intake & human approval preservation
    let mut allowed = BTreeSet::new();
    allowed.insert(prj_a.clone());
    let ts_report = reconcile_pending_timesheets(
        &[
            PendingTimesheetEntry {
                timesheet_id: "TS-1".to_string(),
                project_id: prj_a.clone(),
                activity_id: a100.clone(),
                resource_id: res_crane.clone(),
                reported_hours: ExactDecimal::from_i64(8),
                submitter: "crew-lead".to_string(),
                approval_owner: "pm-owner".to_string(),
                approval_status: TimesheetApprovalStatus::ApprovedByOwner,
            },
            PendingTimesheetEntry {
                timesheet_id: "TS-2".to_string(),
                project_id: prj_a,
                activity_id: a100.clone(),
                resource_id: res_crane.clone(),
                reported_hours: ExactDecimal::from_i64(6),
                submitter: "crew-lead".to_string(),
                approval_owner: "pm-owner".to_string(),
                approval_status: TimesheetApprovalStatus::PendingHumanApproval,
            },
        ],
        &allowed,
    )
    .unwrap();
    assert_eq!(ts_report.approved_entries.len(), 1);
    assert_eq!(ts_report.held_pending_or_rejected_entries.len(), 1);

    // Out-of-scope timesheet rejected cleanly
    assert!(matches!(
        reconcile_pending_timesheets(
            &[PendingTimesheetEntry {
                timesheet_id: "TS-BAD".to_string(),
                project_id: prj_closed,
                activity_id: a100,
                resource_id: res_crane,
                reported_hours: ExactDecimal::from_i64(4),
                submitter: "ext".to_string(),
                approval_owner: "ext-pm".to_string(),
                approval_status: TimesheetApprovalStatus::ApprovedByOwner,
            }],
            &allowed,
        ),
        Err(PortfolioGovernanceError::TimesheetScopeDenied { .. })
    ));
}
