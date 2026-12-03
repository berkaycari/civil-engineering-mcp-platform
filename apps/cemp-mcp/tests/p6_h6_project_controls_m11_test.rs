//! P6-H6 Project Controls Integrated Tests:
//! Two-revision engineering/construction model producing CPM schedule, typed 6-sheet Excel,
//! Primavera XER/PMXML, manifest registration, currency reconciliation (`0.01`),
//! `Unknown` vs `0`, stale/unexplained lineage rejection, and revision-impact traceability.

use cemp_excel::{inspect_workbook, CellValue};
use cemp_mcp::workflows::{
    execute_project_controls_bundle, preview_project_controls_revision_impact,
    validate_project_controls_lineage, ProjectControlsBundlePaths, ProjectControlsError,
    ProjectControlsLinkRecord, ProjectControlsSourceContext, ResourceRateMetadata,
    ERROR_STALE_LINKED_QUANTITY, ERROR_UNEXPLAINED_MANY_TO_MANY,
};
use cemp_primavera::{build_synthetic_test_xer_template, PrimaveraExportVersion};
use cemp_project::manifest::{ArtifactFreshness, ArtifactIntegrity, ArtifactManifest};
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId, CalendarType,
    CostAccount, CostAccountId, CostAmount, CpmConfig, CurrencyCode, Dependency, DependencyId,
    ExactDecimal, LagCalendarBasis, Money, PercentComplete, PercentCompleteType, Project,
    ProjectId, RelationshipType, Resource, ResourceAssignment, ResourceAssignmentId, ResourceId,
    ResourceType, ResourceUnit, ScheduleDateTime, ScheduleDuration, ScheduleMode, ScheduleModel,
    SignedDuration, TimeOfDay, TimeZoneId, WbsElement, WbsId, WorkingInterval, WorkingWeek,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

fn cont_8h_week() -> WorkingWeek {
    WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
        TimeOfDay::hm(8, 0).unwrap(),
        TimeOfDay::hm(16, 0).unwrap(),
    )])
}

fn usd(raw: &str) -> CostAmount {
    CostAmount::Known(Money::new(
        ExactDecimal::parse(raw).unwrap(),
        CurrencyCode::new("USD").unwrap(),
    ))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn build_fixture_schedule(
    revision: u64,
    fnd_hours: i64,
    fnd_conc_qty: &str,
    fnd_conc_cost: &str,
) -> ScheduleModel {
    let prj_id = ProjectId::new("PRJ-P6-H6").unwrap();
    let cal_id = CalendarId::new("CAL-STD").unwrap();
    let project = Project {
        project_id: prj_id.clone(),
        project_code: "P6-H6-CTRL".to_string(),
        name: "Integrated Bridge Pier Package".to_string(),
        description: None,
        project_start: Some(ScheduleDateTime::utc(2025, 4, 1, 8, 0, 0).unwrap()),
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: Some(cal_id.clone()),
        base_currency: CurrencyCode::new("USD").unwrap(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };
    let mut model = ScheduleModel::new(project);
    model.revision.schedule_revision = revision;

    model.calendars = vec![Calendar {
        calendar_id: cal_id.clone(),
        project_id: prj_id.clone(),
        name: "Standard 5x8 UTC".to_string(),
        calendar_type: CalendarType::Project,
        time_zone: TimeZoneId::utc(),
        default_working_week: cont_8h_week(),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        adapter_extensions: BTreeMap::new(),
    }];

    model.wbs = vec![
        WbsElement {
            wbs_id: WbsId::new("WBS-ROOT").unwrap(),
            project_id: prj_id.clone(),
            wbs_code: "1".to_string(),
            name: "Substructure & Superstructure".to_string(),
            parent_wbs_id: None,
            display_order: 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        WbsElement {
            wbs_id: WbsId::new("WBS-FND").unwrap(),
            project_id: prj_id.clone(),
            wbs_code: "1.1".to_string(),
            name: "Foundations".to_string(),
            parent_wbs_id: Some(WbsId::new("WBS-ROOT").unwrap()),
            display_order: 2,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        WbsElement {
            wbs_id: WbsId::new("WBS-STL").unwrap(),
            project_id: prj_id.clone(),
            wbs_code: "1.2".to_string(),
            name: "Steel Framing".to_string(),
            parent_wbs_id: Some(WbsId::new("WBS-ROOT").unwrap()),
            display_order: 3,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    model.cost_accounts = vec![
        CostAccount {
            cost_account_id: CostAccountId::new("CA-CONC").unwrap(),
            project_id: prj_id.clone(),
            account_code: "03-3000".to_string(),
            name: "Structural Concrete".to_string(),
            parent_cost_account_id: None,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        CostAccount {
            cost_account_id: CostAccountId::new("CA-STEEL").unwrap(),
            project_id: prj_id.clone(),
            account_code: "05-1200".to_string(),
            name: "Structural Steel".to_string(),
            parent_cost_account_id: None,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    model.resources = vec![
        Resource {
            resource_id: ResourceId::new("RES-CONC").unwrap(),
            project_id: prj_id.clone(),
            resource_code: "CONC-M3".to_string(),
            name: "Ready-Mix C40 Concrete".to_string(),
            description: None,
            resource_type: ResourceType::Material,
            unit_of_measure: ResourceUnit::CubicMeters,
            default_calendar_id: Some(cal_id.clone()),
            default_currency: Some(CurrencyCode::new("USD").unwrap()),
            unit_cost: usd("100.00"),
            adapter_extensions: BTreeMap::new(),
        },
        Resource {
            resource_id: ResourceId::new("RES-STEEL-CREW").unwrap(),
            project_id: prj_id.clone(),
            resource_code: "STL-HR".to_string(),
            name: "Steel Erection Crew".to_string(),
            description: None,
            resource_type: ResourceType::Labor,
            unit_of_measure: ResourceUnit::Hours,
            default_calendar_id: Some(cal_id.clone()),
            default_currency: Some(CurrencyCode::new("USD").unwrap()),
            unit_cost: usd("150.00"),
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let unknown_cost = || CostAmount::Unknown { reason: None };

    model.activities = vec![
        Activity {
            activity_id: ActivityId::new("ACT-FND").unwrap(),
            project_id: prj_id.clone(),
            activity_code: "A100".to_string(),
            name: "Pier Foundation Pour".to_string(),
            description: None,
            wbs_id: Some(WbsId::new("WBS-FND").unwrap()),
            activity_type: ActivityType::TaskDependent,
            original_duration: ScheduleDuration::from_hours(fnd_hours).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(fnd_hours).unwrap()),
            actual_duration: Some(ScheduleDuration::ZERO),
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: Some(CostAccountId::new("CA-CONC").unwrap()),
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: ActivityId::new("ACT-STL-A").unwrap(),
            project_id: prj_id.clone(),
            activity_code: "A200".to_string(),
            name: "Steel Girder Span A".to_string(),
            description: None,
            wbs_id: Some(WbsId::new("WBS-STL").unwrap()),
            activity_type: ActivityType::TaskDependent,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: Some(ScheduleDuration::ZERO),
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: Some(CostAccountId::new("CA-STEEL").unwrap()),
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: ActivityId::new("ACT-STL-B").unwrap(),
            project_id: prj_id.clone(),
            activity_code: "A210".to_string(),
            name: "Steel Girder Span B".to_string(),
            description: None,
            wbs_id: Some(WbsId::new("WBS-STL").unwrap()),
            activity_type: ActivityType::TaskDependent,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: Some(ScheduleDuration::ZERO),
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: Some(CostAccountId::new("CA-STEEL").unwrap()),
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        // Explicit known-zero activity cost carried via resource assignment
        Activity {
            activity_id: ActivityId::new("ACT-ZERO").unwrap(),
            project_id: prj_id.clone(),
            activity_code: "A300".to_string(),
            name: "Owner Inspection Zero Cost".to_string(),
            description: None,
            wbs_id: Some(WbsId::new("WBS-ROOT").unwrap()),
            activity_type: ActivityType::TaskDependent,
            original_duration: ScheduleDuration::from_hours(8).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(8).unwrap()),
            actual_duration: Some(ScheduleDuration::ZERO),
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
        // Explicit Unknown cost activity (must NEVER render as 0)
        Activity {
            activity_id: ActivityId::new("ACT-UNKNOWN").unwrap(),
            project_id: prj_id.clone(),
            activity_code: "A400".to_string(),
            name: "Unquoted Bearing Replacement".to_string(),
            description: None,
            wbs_id: Some(WbsId::new("WBS-ROOT").unwrap()),
            activity_type: ActivityType::TaskDependent,
            original_duration: ScheduleDuration::from_hours(8).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(8).unwrap()),
            actual_duration: Some(ScheduleDuration::ZERO),
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id),
            budgeted_cost: CostAmount::Unknown {
                reason: Some("Pending supplier quote".to_string()),
            },
            actual_cost: CostAmount::Unknown {
                reason: Some("Not started".to_string()),
            },
            remaining_cost: CostAmount::Unknown {
                reason: Some("Pending supplier quote".to_string()),
            },
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    model.dependencies = vec![
        Dependency {
            dependency_id: DependencyId::new("DEP-1").unwrap(),
            project_id: prj_id.clone(),
            predecessor_activity_id: ActivityId::new("ACT-FND").unwrap(),
            successor_activity_id: ActivityId::new("ACT-STL-A").unwrap(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("DEP-2").unwrap(),
            project_id: prj_id.clone(),
            predecessor_activity_id: ActivityId::new("ACT-STL-A").unwrap(),
            successor_activity_id: ActivityId::new("ACT-STL-B").unwrap(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("DEP-3").unwrap(),
            project_id: prj_id.clone(),
            predecessor_activity_id: ActivityId::new("ACT-STL-B").unwrap(),
            successor_activity_id: ActivityId::new("ACT-ZERO").unwrap(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("DEP-4").unwrap(),
            project_id: prj_id.clone(),
            predecessor_activity_id: ActivityId::new("ACT-ZERO").unwrap(),
            successor_activity_id: ActivityId::new("ACT-UNKNOWN").unwrap(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::ZERO,
            lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    model.resource_assignments = vec![
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-FND").unwrap(),
            project_id: prj_id.clone(),
            activity_id: ActivityId::new("ACT-FND").unwrap(),
            resource_id: ResourceId::new("RES-CONC").unwrap(),
            cost_account_id: Some(CostAccountId::new("CA-CONC").unwrap()),
            unit_of_measure: ResourceUnit::CubicMeters,
            planned_quantity: Some(ExactDecimal::parse(fnd_conc_qty).unwrap()),
            actual_quantity: Some(ExactDecimal::ZERO),
            remaining_quantity: Some(ExactDecimal::parse(fnd_conc_qty).unwrap()),
            planned_cost: usd(fnd_conc_cost),
            actual_cost: usd("0.00"),
            remaining_cost: usd(fnd_conc_cost),
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-STL-A").unwrap(),
            project_id: prj_id.clone(),
            activity_id: ActivityId::new("ACT-STL-A").unwrap(),
            resource_id: ResourceId::new("RES-STEEL-CREW").unwrap(),
            cost_account_id: Some(CostAccountId::new("CA-STEEL").unwrap()),
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(ExactDecimal::from_i64(40)),
            actual_quantity: Some(ExactDecimal::ZERO),
            remaining_quantity: Some(ExactDecimal::from_i64(40)),
            planned_cost: usd("6000.00"),
            actual_cost: usd("0.00"),
            remaining_cost: usd("6000.00"),
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-STL-B").unwrap(),
            project_id: prj_id.clone(),
            activity_id: ActivityId::new("ACT-STL-B").unwrap(),
            resource_id: ResourceId::new("RES-STEEL-CREW").unwrap(),
            cost_account_id: Some(CostAccountId::new("CA-STEEL").unwrap()),
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(ExactDecimal::from_i64(27)),
            actual_quantity: Some(ExactDecimal::ZERO),
            remaining_quantity: Some(ExactDecimal::from_i64(27)),
            planned_cost: usd("4000.00"),
            actual_cost: usd("0.00"),
            remaining_cost: usd("4000.00"),
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("ASN-ZERO").unwrap(),
            project_id: prj_id,
            activity_id: ActivityId::new("ACT-ZERO").unwrap(),
            resource_id: ResourceId::new("RES-STEEL-CREW").unwrap(),
            cost_account_id: None,
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(ExactDecimal::ZERO),
            actual_quantity: Some(ExactDecimal::ZERO),
            remaining_quantity: Some(ExactDecimal::ZERO),
            planned_cost: usd("0.00"),
            actual_cost: usd("0.00"),
            remaining_cost: usd("0.00"),
            adapter_extensions: BTreeMap::new(),
        },
    ];

    model
}

fn build_links(
    rev: u64,
    cad_sha: &str,
    boq_sha: &str,
    fnd_qty: &str,
    split_rationale: Option<&str>,
) -> (Vec<ProjectControlsLinkRecord>, ProjectControlsSourceContext) {
    let links = vec![
        ProjectControlsLinkRecord {
            link_id: "LNK-FND-01".to_string(),
            source_element_id: "CAD-PIER-FND".to_string(),
            source_artifact_path: "cad/pier_model.dxf".to_string(),
            source_artifact_sha256: cad_sha.to_string(),
            source_revision: rev,
            quantity: fnd_qty.to_string(),
            quantity_unit: "m3".to_string(),
            activity_id: "ACT-FND".to_string(),
            allocation_fraction: "1.0".to_string(),
            allocation_rationale: Some("Direct 1:1 footing concrete volume".to_string()),
        },
        ProjectControlsLinkRecord {
            link_id: "LNK-STL-A".to_string(),
            source_element_id: "BOQ-GIRDER-FRAME".to_string(),
            source_artifact_path: "boq/steel_takeoff.json".to_string(),
            source_artifact_sha256: boq_sha.to_string(),
            source_revision: rev,
            quantity: "60.0".to_string(),
            quantity_unit: "t".to_string(),
            activity_id: "ACT-STL-A".to_string(),
            allocation_fraction: "0.60".to_string(),
            allocation_rationale: split_rationale.map(str::to_string),
        },
        ProjectControlsLinkRecord {
            link_id: "LNK-STL-B".to_string(),
            source_element_id: "BOQ-GIRDER-FRAME".to_string(),
            source_artifact_path: "boq/steel_takeoff.json".to_string(),
            source_artifact_sha256: boq_sha.to_string(),
            source_revision: rev,
            quantity: "40.0".to_string(),
            quantity_unit: "t".to_string(),
            activity_id: "ACT-STL-B".to_string(),
            allocation_fraction: "0.40".to_string(),
            allocation_rationale: split_rationale.map(str::to_string),
        },
    ];
    let mut digests = BTreeMap::new();
    digests.insert("cad/pier_model.dxf".to_string(), cad_sha.to_string());
    digests.insert("boq/steel_takeoff.json".to_string(), boq_sha.to_string());
    let ctx = ProjectControlsSourceContext {
        current_project_revision: rev,
        expected_artifact_sha256_by_path: digests,
    };
    (links, ctx)
}

#[test]
fn p6_h6_two_revision_project_controls_bundle_excel_primavera_manifest_and_fail_closed_checks() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    let manifest_path = ws.join("manifest.json");
    ArtifactManifest::new("PRJ-P6-H6", 1)
        .save_atomically(&manifest_path)
        .unwrap();

    let cad_rev1_sha = sha256_hex(b"DXF-PIER-REV1-120M3");
    let boq_sha = sha256_hex(b"BOQ-GIRDER-100T");
    let cad_rev2_sha = sha256_hex(b"DXF-PIER-REV2-150M3");

    let rev1_model = build_fixture_schedule(1, 16, "120.0", "12000.00");
    let (rev1_links, rev1_ctx) = build_links(
        1,
        &cad_rev1_sha,
        &boq_sha,
        "120.0",
        Some("Span A holds 60% crane tonnage, Span B holds 40% crane tonnage"),
    );

    let rate_meta = vec![
        ResourceRateMetadata {
            resource_id: "RES-CONC".to_string(),
            rate_effective_date: "2025-01-01".to_string(),
            rate_basis_note: "Q1 2025 Batch Plant Contract Rate".to_string(),
        },
        ResourceRateMetadata {
            resource_id: "RES-STEEL-CREW".to_string(),
            rate_effective_date: "2025-01-15".to_string(),
            rate_basis_note: "Union Steel Erection Composite Rate".to_string(),
        },
    ];

    let paths_rev1 = ProjectControlsBundlePaths {
        schedule_model_rel_path: "outputs/rev1/schedule.json".to_string(),
        workbook_xlsx_rel_path: "outputs/rev1/project_controls.xlsx".to_string(),
        export_xer_rel_path: "outputs/rev1/schedule.xer".to_string(),
        export_pmxml_rel_path: "outputs/rev1/schedule.xml".to_string(),
        lineage_report_rel_path: Some("outputs/rev1/lineage.json".to_string()),
    };

    let tpl = build_synthetic_test_xer_template(&PrimaveraExportVersion::P6R23_12);
    let bundle1 = execute_project_controls_bundle(
        ws,
        &rev1_model,
        &rev1_links,
        &rev1_ctx,
        &rate_meta,
        &CpmConfig::default(),
        Some(tpl.clone()),
        &paths_rev1,
    )
    .unwrap();

    assert!(bundle1.pmxml_structurally_verified);
    assert!(bundle1.verification.manifest_all_valid);
    assert!(bundle1.verification.workbook_has_unknown_sentinel_cells);
    assert_eq!(
        bundle1.verification.worksheet_names,
        vec![
            "WorkPackages",
            "ResourcesAndRates",
            "CostAccounts",
            "CashFlowWeekly",
            "CashFlowMonthly",
            "LineageProvenance",
        ]
    );
    assert!(
        bundle1
            .workbook
            .reconciliation
            .wbs_rollups_reconcile_within_tolerance
    );
    assert!(
        bundle1
            .workbook
            .reconciliation
            .cost_account_totals_reconcile_within_tolerance
    );
    assert!(
        bundle1
            .workbook
            .reconciliation
            .cash_flow_weekly_reconciles_within_tolerance
    );
    assert!(
        bundle1
            .workbook
            .reconciliation
            .cash_flow_monthly_reconciles_within_tolerance
    );

    // Inspect serialized Excel workbook directly to prove Unknown != 0
    let inspected = inspect_workbook(ws.join(&paths_rev1.workbook_xlsx_rel_path)).unwrap();
    let wp_sheet = inspected
        .worksheets
        .iter()
        .find(|s| s.name == "WorkPackages")
        .unwrap();
    let zero_row = wp_sheet
        .cells
        .iter()
        .find(|c| matches!(&c.value, CellValue::Text(t) if t == "ACT-ZERO"))
        .unwrap()
        .row;
    let unknown_row = wp_sheet
        .cells
        .iter()
        .find(|c| matches!(&c.value, CellValue::Text(t) if t == "ACT-UNKNOWN"))
        .unwrap()
        .row;
    let zero_planned_cell = wp_sheet
        .cells
        .iter()
        .find(|c| c.row == zero_row && c.column == 8)
        .unwrap();
    let unknown_planned_cell = wp_sheet
        .cells
        .iter()
        .find(|c| c.row == unknown_row && c.column == 8)
        .unwrap();
    assert_eq!(zero_planned_cell.value, CellValue::Number(0.0));
    assert_eq!(
        unknown_planned_cell.value,
        CellValue::Text("UNKNOWN".to_string())
    );

    // 1. Stale linked quantity check fails closed
    let (stale_links, mut stale_ctx) = build_links(
        1,
        &cad_rev1_sha,
        &boq_sha,
        "120.0",
        Some("Span A 60% / Span B 40%"),
    );
    stale_ctx.current_project_revision = 2;
    let stale_err = validate_project_controls_lineage(&rev1_model, &stale_links, &stale_ctx)
        .expect_err("stale revision link must fail closed");
    assert!(matches!(
        stale_err,
        ProjectControlsError::StaleLinkedQuantity { ref code, .. } if code == ERROR_STALE_LINKED_QUANTITY
    ));

    // Hash mismatch check also fails closed
    let mut bad_hash_ctx = rev1_ctx.clone();
    bad_hash_ctx
        .expected_artifact_sha256_by_path
        .insert("cad/pier_model.dxf".to_string(), cad_rev2_sha.clone());
    let hash_err = validate_project_controls_lineage(&rev1_model, &rev1_links, &bad_hash_ctx)
        .expect_err("hash mismatch link must fail closed");
    assert!(matches!(
        hash_err,
        ProjectControlsError::StaleLinkedQuantity { ref code, .. } if code == ERROR_STALE_LINKED_QUANTITY
    ));

    // 2. Unexplained many-to-many split check fails closed
    let (unexplained_links, rev2_ctx_tmp) = build_links(2, &cad_rev2_sha, &boq_sha, "150.0", None);
    let m2m_err = validate_project_controls_lineage(&rev1_model, &unexplained_links, &rev2_ctx_tmp)
        .expect_err("split without allocation_rationale must fail closed");
    assert!(matches!(
        m2m_err,
        ProjectControlsError::UnexplainedManyToManyAllocation { ref code, .. } if code == ERROR_UNEXPLAINED_MANY_TO_MANY
    ));

    // 3. Revision 2 update + revision-impact traceability back to CAD element and forecast delta
    let rev2_model = build_fixture_schedule(2, 32, "150.0", "15000.00");
    let (rev2_links, rev2_ctx) = build_links(
        2,
        &cad_rev2_sha,
        &boq_sha,
        "150.0",
        Some("Span A holds 60% crane tonnage, Span B holds 40% crane tonnage"),
    );

    let impact = preview_project_controls_revision_impact(
        &rev1_model,
        &rev1_links,
        &rev1_ctx,
        &rev2_model,
        &rev2_links,
        &rev2_ctx,
        &CpmConfig::default(),
    )
    .unwrap();

    assert_eq!(impact.previous_revision, 1);
    assert_eq!(impact.next_revision, 2);
    let fnd_delta = impact
        .changed_activities
        .iter()
        .find(|a| a.activity_id == "ACT-FND")
        .expect("ACT-FND impact must appear");
    assert_ne!(
        fnd_delta.early_finish_before_ticks,
        fnd_delta.early_finish_after_ticks
    );
    assert_eq!(
        fnd_delta
            .cost_forecast_delta_by_currency
            .get("USD")
            .map(String::as_str),
        Some("3000")
    );
    assert_eq!(fnd_delta.changed_source_elements.len(), 1);
    let src_delta = &fnd_delta.changed_source_elements[0];
    assert_eq!(src_delta.source_element_id, "CAD-PIER-FND");
    assert_eq!(src_delta.quantity_before.as_deref(), Some("120.0"));
    assert_eq!(src_delta.quantity_after.as_deref(), Some("150.0"));
    assert_eq!(
        src_delta.source_artifact_sha256_before.as_deref(),
        Some(cad_rev1_sha.as_str())
    );
    assert_eq!(
        src_delta.source_artifact_sha256_after.as_deref(),
        Some(cad_rev2_sha.as_str())
    );
    assert!(!impact.monthly_cash_flow_deltas.is_empty());

    // Advance manifest revision to 2 and publish rev2 bundle cleanly
    let mut m2 = ArtifactManifest::load_from_file(&manifest_path).unwrap();
    m2.project_revision = 2;
    m2.update_stale_flags();
    m2.save_atomically(&manifest_path).unwrap();

    let paths_rev2 = ProjectControlsBundlePaths {
        schedule_model_rel_path: "outputs/rev2/schedule.json".to_string(),
        workbook_xlsx_rel_path: "outputs/rev2/project_controls.xlsx".to_string(),
        export_xer_rel_path: "outputs/rev2/schedule.xer".to_string(),
        export_pmxml_rel_path: "outputs/rev2/schedule.xml".to_string(),
        lineage_report_rel_path: Some("outputs/rev2/lineage.json".to_string()),
    };
    let bundle2 = execute_project_controls_bundle(
        ws,
        &rev2_model,
        &rev2_links,
        &rev2_ctx,
        &rate_meta,
        &CpmConfig::default(),
        Some(tpl),
        &paths_rev2,
    )
    .unwrap();
    assert!(!bundle2.verification.manifest_all_valid);
    for item in &bundle2.verification.manifest_report.items {
        if item.path.starts_with("outputs/rev1/") {
            assert_eq!(item.integrity, ArtifactIntegrity::Valid);
            assert_eq!(item.freshness, ArtifactFreshness::Stale);
            assert!(!item.is_deliverable);
        } else if item.path.starts_with("outputs/rev2/") {
            assert_eq!(item.integrity, ArtifactIntegrity::Valid);
            assert_eq!(item.freshness, ArtifactFreshness::Current);
            assert!(item.is_deliverable);
        }
    }
    assert!(bundle2.pmxml_structurally_verified);
}
