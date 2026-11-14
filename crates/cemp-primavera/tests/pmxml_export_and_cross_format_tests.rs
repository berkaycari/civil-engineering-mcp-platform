use cemp_primavera::{
    build_synthetic_test_xer_template, export_schedule_model_to_pmxml,
    export_schedule_model_to_xer, write_export_artifact_atomic, CompatibilityGatePolicy,
    ExportArtifactCertification, ExportFileWriteError, P6ChecksumStatus, PmxmlExportError,
    PmxmlExportOptions, PmxmlSchemaSource, PrimaveraExportMode, PrimaveraExportVersion,
    XerExportOptions,
};
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarDate, CalendarException,
    CalendarExceptionKind, CalendarId, CalendarType, ConstraintId, ConstraintScope,
    ConstraintStrength, ConstraintType, CostAmount, CurrencyCode, Dependency, DependencyId,
    ExactDecimal, HumanReviewId, HumanReviewRecord, LagCalendarBasis, LocalCalendarDateTime, Money,
    PercentCompleteType, Project, ProjectId, RelationshipType, Resource, ResourceAssignment,
    ResourceAssignmentId, ResourceId, ResourceType, ResourceUnit, ReviewDecision, ReviewerId,
    ReviewerIdentity, ScheduleAuthorityStatus, ScheduleConstraint, ScheduleDateTime,
    ScheduleDuration, ScheduleMode, ScheduleModel, SignedDuration, SourceProvenance, TimeOfDay,
    TimeZoneId, TimestampUtc, WbsElement, WbsId, WorkingInterval, WorkingWeek,
    HUMAN_REVIEW_SCHEMA_VERSION,
};
use chrono::{NaiveDate, NaiveTime};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::BTreeMap;

fn dt(y: i32, m: u32, d: u32, h: u32, min: u32) -> ScheduleDateTime {
    let nd = NaiveDate::from_ymd_opt(y, m, d).unwrap();
    let nt = NaiveTime::from_hms_opt(h, min, 0).unwrap();
    ScheduleDateTime::LocalDateTime {
        date_time: LocalCalendarDateTime(nd.and_time(nt)),
        time_zone: Some(TimeZoneId::utc()),
    }
}

fn tod(h: u8, m: u8) -> TimeOfDay {
    TimeOfDay::new(h, m, 0).unwrap()
}

fn build_xml_and_cross_format_model() -> ScheduleModel {
    let proj_id = ProjectId::new("PRJ-PMXML-01").unwrap();
    let cal_id = CalendarId::new("CAL-STD").unwrap();
    let wbs_id = WbsId::new("WBS-STRUCT").unwrap();
    let curr = CurrencyCode::new("EUR").unwrap();

    let project = Project {
        project_id: proj_id.clone(),
        project_code: "BLD-1".to_string(),
        name: "Tower A & B <Main> \"Phase\" '1' — Şantiye".to_string(),
        description: None,
        project_start: Some(dt(2026, 7, 1, 8, 0)),
        planned_project_finish: Some(dt(2026, 7, 20, 17, 0)),
        data_date: Some(dt(2026, 7, 1, 8, 0)),
        default_calendar_id: Some(cal_id.clone()),
        base_currency: curr.clone(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let cal = Calendar {
        calendar_id: cal_id.clone(),
        project_id: proj_id.clone(),
        name: "5-Day 8h & Special".to_string(),
        calendar_type: CalendarType::Global,
        default_working_week: WorkingWeek::five_day_mon_fri(vec![
            WorkingInterval::new(tod(8, 0), tod(12, 0)),
            WorkingInterval::new(tod(13, 0), tod(17, 0)),
        ]),
        holidays: Vec::new(),
        exceptions: vec![CalendarException {
            start_date: CalendarDate(NaiveDate::from_ymd_opt(2026, 7, 15).unwrap()),
            end_date: CalendarDate(NaiveDate::from_ymd_opt(2026, 7, 15).unwrap()),
            kind: CalendarExceptionKind::NonWorking,
            intervals: Vec::new(),
            reason: Some("Holiday".to_string()),
        }],
        time_zone: TimeZoneId::utc(),
        adapter_extensions: BTreeMap::new(),
    };

    let wbs = vec![WbsElement {
        wbs_id: wbs_id.clone(),
        project_id: proj_id.clone(),
        wbs_code: "STR".to_string(),
        name: "Superstructure & Steel <Core>".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];

    let a1 = ActivityId::new("A100").unwrap();
    let a2 = ActivityId::new("A200").unwrap();
    let a3 = ActivityId::new("A300").unwrap();
    let a4 = ActivityId::new("A400").unwrap();

    let unknown_cost = || CostAmount::unknown_with_reason("Assignment-level cost");

    let activities = vec![
        Activity {
            activity_id: a1.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(wbs_id.clone()),
            activity_code: "A100".to_string(),
            name: "Footing & Rebar \"Lot 1\"".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: None,
            percent_complete: None,
            planned_start: Some(dt(2026, 7, 1, 8, 0)),
            planned_finish: Some(dt(2026, 7, 2, 17, 0)),
            actual_start: None,
            actual_finish: None,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: None,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: a2.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(wbs_id.clone()),
            activity_code: "A200".to_string(),
            name: "Columns Pour".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::InProgress,
            percent_complete_type: PercentCompleteType::Physical,
            original_duration: ScheduleDuration::from_hours(24).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(12).unwrap()),
            actual_duration: Some(ScheduleDuration::from_hours(12).unwrap()),
            percent_complete: None,
            planned_start: Some(dt(2026, 7, 3, 8, 0)),
            planned_finish: Some(dt(2026, 7, 7, 17, 0)),
            actual_start: Some(dt(2026, 7, 3, 8, 0)),
            actual_finish: None,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: None,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: a3.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(wbs_id.clone()),
            activity_code: "A300".to_string(),
            name: "Slab Formwork".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_hours(16).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
            actual_duration: None,
            percent_complete: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            calendar_id: Some(cal_id),
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: None,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: a4.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(wbs_id),
            activity_code: "A400".to_string(),
            name: "Handover Milestone".to_string(),
            description: None,
            activity_type: ActivityType::FinishMilestone,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_seconds(0).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_seconds(0).unwrap()),
            actual_duration: None,
            percent_complete: None,
            planned_start: None,
            planned_finish: Some(dt(2026, 7, 20, 17, 0)),
            actual_start: None,
            actual_finish: None,
            calendar_id: None,
            budgeted_cost: unknown_cost(),
            actual_cost: unknown_cost(),
            remaining_cost: unknown_cost(),
            cost_account_id: None,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let dependencies = vec![
        Dependency {
            dependency_id: DependencyId::new("D1").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a1.clone(),
            successor_activity_id: a2.clone(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::from_hours(4).unwrap(),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("D2").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a2.clone(),
            successor_activity_id: a3.clone(),
            relationship_type: RelationshipType::Ss,
            lag: SignedDuration::from_hours(-2).unwrap(),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("D3").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a3.clone(),
            successor_activity_id: a4.clone(),
            relationship_type: RelationshipType::Ff,
            lag: SignedDuration::from_seconds(0),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("D4").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a1,
            successor_activity_id: a4.clone(),
            relationship_type: RelationshipType::Sf,
            lag: SignedDuration::from_seconds(0),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let r_id = ResourceId::new("R-CRANE").unwrap();
    let resources = vec![Resource {
        resource_id: r_id.clone(),
        project_id: proj_id.clone(),
        resource_code: "CRANE-1".to_string(),
        name: "Tower Crane & Operator".to_string(),
        description: None,
        resource_type: ResourceType::Equipment,
        unit_of_measure: ResourceUnit::EquipmentHours,
        default_calendar_id: None,
        default_currency: Some(curr.clone()),
        unit_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(250), curr.clone())),
        adapter_extensions: BTreeMap::new(),
    }];

    let resource_assignments = vec![ResourceAssignment {
        resource_assignment_id: ResourceAssignmentId::new("RA-CRANE-1").unwrap(),
        project_id: proj_id.clone(),
        activity_id: a2,
        resource_id: r_id,
        cost_account_id: None,
        unit_of_measure: ResourceUnit::EquipmentHours,
        planned_quantity: Some(ExactDecimal::from_i64(24)),
        actual_quantity: Some(ExactDecimal::from_i64(12)),
        remaining_quantity: Some(ExactDecimal::from_i64(12)),
        planned_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(6000), curr.clone())),
        actual_cost: CostAmount::known_zero(curr),
        remaining_cost: CostAmount::unknown_with_reason("Uninvoiced rental rate"),
        adapter_extensions: BTreeMap::new(),
    }];

    let constraints = vec![ScheduleConstraint {
        constraint_id: ConstraintId::new("C-END").unwrap(),
        project_id: proj_id,
        scope: ConstraintScope::Activity(a4),
        constraint_type: ConstraintType::FinishOnOrBefore,
        strength: ConstraintStrength::Hard,
        constraint_date: Some(dt(2026, 7, 20, 17, 0)),
        description: None,
        source: Some("contract".to_string()),
        metadata: BTreeMap::new(),
    }];

    let mut model = ScheduleModel::new(project);
    model.wbs = wbs;
    model.calendars = vec![cal];
    model.activities = activities;
    model.dependencies = dependencies;
    model.resources = resources;
    model.resource_assignments = resource_assignments;
    model.constraints = constraints;
    model.authority_status = ScheduleAuthorityStatus::ModelSchemaValidated;
    let sha = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(sha);
    model.validate_strict().unwrap();
    model
}

#[test]
fn pmxml_uses_native_oracle_business_objects_and_validates_strictly_with_honest_gates() {
    let model = build_xml_and_cross_format_model();

    // 1. RequireVerifiedNativeCompatibility blocks strict PMXML without official XSD
    let blocked =
        export_schedule_model_to_pmxml(&model, &PmxmlExportOptions::default(), None, None)
            .expect_err("strict PMXML without Oracle XSD cannot certify ImportReady");
    match blocked {
        PmxmlExportError::Blocked { diagnostics, .. } => {
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "PMXML_OFFICIAL_XSD_UNAVAILABLE"));
        }
        other => panic!("{other}"),
    }

    // 2. AllowSyntheticProfileOnly produces well-formed native Oracle PMXML across P6 versions
    let opts = PmxmlExportOptions {
        target_version: PrimaveraExportVersion::P6R24_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        schema_source: PmxmlSchemaSource::NoneAvailable,
        ..Default::default()
    };
    let res =
        export_schedule_model_to_pmxml(&model, &opts, None, None).expect("PMXML export succeeds");

    assert_eq!(
        res.manifest.certification,
        ExportArtifactCertification::StructurallyVerifiedSyntheticOnly
    );
    assert!(res.validation_report.syntax_well_formed);
    assert!(res.validation_report.foreign_keys_verified);
    assert!(res.validation_report.pmxml_profile_validated);
    assert!(!res.validation_report.xsd_schema_validated);
    assert!(matches!(
        res.manifest.checksum_status,
        P6ChecksumStatus::NotGeneratedUnverified { .. }
    ));

    // Must be native Oracle APIBusinessObjects, NOT Microsoft Project XML
    assert!(res.text_utf8.contains("<APIBusinessObjects xmlns=\"http://xmlns.oracle.com/Primavera/P6/V24.12/API/BusinessObjects\">"));
    assert!(!res.text_utf8.contains("schemas.microsoft.com/project"));

    // XML special chars & Turkish UTF-8 properly escaped and unescaped back cleanly
    assert!(res.text_utf8.contains("Tower A &amp; B &lt;Main&gt;"));
    assert!(res.text_utf8.contains("Şantiye"));
    let mut reader = Reader::from_str(&res.text_utf8);
    let mut buf = Vec::new();
    let mut found_proj_name = false;
    let mut in_project = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                if e.name().as_ref() == "Project" {
                    in_project = true;
                } else if in_project && e.name().as_ref() == "Name" {
                    let txt = reader.read_text(e.to_end().name()).unwrap();
                    let decoded = quick_xml::escape::unescape(&txt).unwrap();
                    if decoded == "Tower A & B <Main> \"Phase\" '1' — Şantiye" {
                        found_proj_name = true;
                    }
                    in_project = false;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => panic!("invalid XML produced: {e}"),
            _ => {}
        }
        buf.clear();
    }
    assert!(
        found_proj_name,
        "unescaped project name did not round-trip in XML"
    );
}

#[test]
fn pmxml_rejects_date_only_without_fabrication_unsupported_version_and_control_bytes() {
    let opts = PmxmlExportOptions {
        target_version: PrimaveraExportVersion::P6R22_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        ..Default::default()
    };

    // 1. DateOnly cannot be silently fabricated as T00:00:00 into xsd:dateTime
    let mut m_date_only = build_xml_and_cross_format_model();
    m_date_only.project.project_start = Some(ScheduleDateTime::DateOnly(CalendarDate(
        NaiveDate::from_ymd_opt(2026, 7, 1).unwrap(),
    )));
    let sha = m_date_only.canonical_sha256().unwrap();
    m_date_only.revision.model_sha256 = Some(sha);
    let err_dt = export_schedule_model_to_pmxml(&m_date_only, &opts, None, None)
        .expect_err("DateOnly must fail under strict PMXML");
    match err_dt {
        PmxmlExportError::Blocked { diagnostics, .. } => {
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "EXPORT_UNREPRESENTABLE_DATETIME"));
        }
        other => panic!("{other}"),
    }

    // 2. Disallowed XML 1.0 control byte rejected in Strict
    let mut m_ctrl = build_xml_and_cross_format_model();
    m_ctrl.activities[0].name = "Bell\u{0007}Activity".to_string();
    let sha2 = m_ctrl.canonical_sha256().unwrap();
    m_ctrl.revision.model_sha256 = Some(sha2);
    assert!(export_schedule_model_to_pmxml(&m_ctrl, &opts, None, None).is_err());

    // 3. Unsupported P6 version rejected cleanly
    let mut bad_ver = opts;
    bad_ver.target_version = PrimaveraExportVersion::Unsupported("18.8".to_string());
    assert!(export_schedule_model_to_pmxml(
        &build_xml_and_cross_format_model(),
        &bad_ver,
        None,
        None
    )
    .is_err());
}

#[test]
fn cross_format_xer_and_pmxml_share_canonical_ids_counts_provenance_and_atomic_write() {
    let mut model = build_xml_and_cross_format_model();
    let prov = SourceProvenance {
        source_document: Some("approved_plan.pdf".to_string()),
        ..Default::default()
    };
    model.activities[0].source_provenance = Some(prov);
    let sha = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(sha.clone());

    let review = HumanReviewRecord {
        schema_version: HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
        review_id: HumanReviewId::new("REV-CROSS-1").unwrap(),
        reviewer: ReviewerIdentity {
            reviewer_id: ReviewerId::new("lead-1").unwrap(),
            display_name: "Lead Planner".to_string(),
            role: Some("Chief Planner".to_string()),
        },
        decision: ReviewDecision::Approved,
        reviewed_at: TimestampUtc::from_ymd_hms(2026, 7, 1, 9, 0, 0).unwrap(),
        decision_rationale: None,
        review_policy_version: "cemp.review_policy.v1".to_string(),
        bound_source_document_hashes: BTreeMap::new(),
        bound_extraction_batch_sha256: "0".repeat(64),
        bound_reviewed_model_sha256: sha,
        bound_project_id: model.project.project_id.clone(),
        bound_schedule_revision: model.revision.schedule_revision,
        field_decisions: Vec::new(),
    };

    let xer_opts = XerExportOptions {
        target_version: PrimaveraExportVersion::P6R22_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        template: Some(build_synthetic_test_xer_template(
            &PrimaveraExportVersion::P6R22_12,
        )),
        ..Default::default()
    };
    let pmxml_opts = PmxmlExportOptions {
        target_version: PrimaveraExportVersion::P6R22_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        reserved_ids: cemp_primavera::ReservedP6Ids {
            template_currency_ids: BTreeMap::from([
                ("USD".into(), 1),
                ("EUR".into(), 2),
                ("TRY".into(), 3),
            ]),
            template_unit_ids: BTreeMap::from([("hr".into(), 10), ("day".into(), 11)]),
            reserved_by_table: BTreeMap::from([
                ("CURRTYPE".into(), [1, 2, 3].into_iter().collect()),
                (
                    "UMEASURE".into(),
                    [10, 11, 12, 13, 14, 15, 16].into_iter().collect(),
                ),
            ]),
        },
        ..Default::default()
    };

    let xer_res = export_schedule_model_to_xer(&model, &xer_opts, None, Some(&review)).unwrap();
    let pmxml_res =
        export_schedule_model_to_pmxml(&model, &pmxml_opts, None, Some(&review)).unwrap();

    // Exact provenance, revision, approval binding, and entity counts match across both formats
    assert_eq!(
        xer_res.manifest.source_model_sha256,
        pmxml_res.manifest.source_model_sha256
    );
    assert_eq!(
        xer_res.manifest.source_schedule_revision,
        pmxml_res.manifest.source_schedule_revision
    );
    assert_eq!(
        xer_res.manifest.human_review_id,
        pmxml_res.manifest.human_review_id
    );
    assert_eq!(
        xer_res.manifest.human_review_sha256,
        pmxml_res.manifest.human_review_sha256
    );
    assert_eq!(
        xer_res.manifest.entity_counts,
        pmxml_res.manifest.entity_counts
    );

    // Same ID allocation decisions across shared canonical layer
    assert_eq!(
        xer_res.manifest.id_mapping.entries,
        pmxml_res.manifest.id_mapping.entries
    );

    // Non-destructive atomic file write helper verification
    let dir = std::env::temp_dir().join(format!("cemp_m76_fs_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let xer_path = dir.join("export.xer");
    let xml_path = dir.join("export.xml");

    let w1 = write_export_artifact_atomic(&xer_res, &xer_path, false, &[]).unwrap();
    assert_eq!(w1.verified_sha256, xer_res.manifest.output_sha256);
    write_export_artifact_atomic(&pmxml_res, &xml_path, false, &[]).unwrap();

    // Refuses overwrite by default
    let ow_err = write_export_artifact_atomic(&xer_res, &xer_path, false, &[])
        .expect_err("must refuse overwrite");
    assert!(matches!(
        ow_err,
        ExportFileWriteError::DestinationAlreadyExists(_)
    ));
    assert_eq!(std::fs::read(&xer_path).unwrap(), xer_res.bytes);

    // Path traversal blocked
    let bad_path = dir.join("../escape.xer");
    assert!(matches!(
        write_export_artifact_atomic(&xer_res, &bad_path, true, &[]),
        Err(ExportFileWriteError::InvalidDestination { .. })
    ));

    let _ = std::fs::remove_dir_all(&dir);
}
