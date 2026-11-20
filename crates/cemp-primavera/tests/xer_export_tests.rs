use cemp_primavera::{
    build_synthetic_test_xer_template, compute_xer_bytes_sha256, export_schedule_model_to_xer,
    parse_xer_bytes, read_and_map_xer_bytes, CompatibilityGatePolicy, ExportArtifactCertification,
    ExportAuthorizationPolicy, ExportExecutionMetadata, ExportIdMappingEntry, IdAllocationOrigin,
    P6ChecksumStatus, PrimaveraExportMode, PrimaveraExportVersion, XerExportError,
    XerExportOptions, XerReadOptions, XerTemplateError, XerTemplateOrigin, XerTemplateSpec,
};
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarDate, CalendarException,
    CalendarExceptionKind, CalendarId, CalendarType, ConstraintId, ConstraintScope,
    ConstraintStrength, ConstraintType, CostAmount, CurrencyCode, Dependency, DependencyId,
    ExactDecimal, HumanReviewId, HumanReviewRecord, LagCalendarBasis, LocalCalendarDateTime, Money,
    PercentComplete, PercentCompleteType, Project, ProjectId, RelationshipType, Resource,
    ResourceAssignment, ResourceAssignmentId, ResourceId, ResourceType, ResourceUnit,
    ReviewDecision, ReviewerId, ReviewerIdentity, ScheduleAuthorityStatus, ScheduleConstraint,
    ScheduleDateTime, ScheduleDuration, ScheduleMode, ScheduleModel, SignedDuration,
    SourceProvenance, TimeOfDay, TimeZoneId, TimestampUtc, WbsElement, WbsId, Weekday,
    WorkingInterval, WorkingWeek, HUMAN_REVIEW_SCHEMA_VERSION,
};
use chrono::{NaiveDate, NaiveTime};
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

fn build_rich_canonical_model() -> ScheduleModel {
    let proj_id = ProjectId::new("PRJ-CANON-01").unwrap();
    let cal5_id = CalendarId::new("CAL-5D-SPLIT").unwrap();
    let cal6_id = CalendarId::new("CAL-6D").unwrap();
    let wbs_root_id = WbsId::new("WBS-ROOT").unwrap();
    let wbs_sub_id = WbsId::new("WBS-SUB").unwrap();
    let curr = CurrencyCode::new("TRY").unwrap();

    let project = Project {
        project_id: proj_id.clone(),
        project_code: "KULE-A".to_string(),
        name: "Yıldırım Kule A Blok İnşaatı".to_string(),
        description: Some("Canonical schedule export verification project".to_string()),
        project_start: Some(dt(2026, 6, 1, 8, 0)),
        planned_project_finish: Some(dt(2026, 6, 30, 17, 0)),
        data_date: Some(dt(2026, 6, 1, 8, 0)),
        default_calendar_id: Some(cal5_id.clone()),
        base_currency: curr.clone(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let split_intervals = vec![
        WorkingInterval::new(tod(8, 0), tod(12, 0)),
        WorkingInterval::new(tod(13, 0), tod(17, 0)),
    ];
    let cal5 = Calendar {
        calendar_id: cal5_id.clone(),
        project_id: proj_id.clone(),
        name: "Standart 5 Gün Çift Vardiya".to_string(),
        calendar_type: CalendarType::Global,
        default_working_week: WorkingWeek::five_day_mon_fri(split_intervals),
        holidays: Vec::new(),
        exceptions: vec![
            CalendarException {
                start_date: CalendarDate(NaiveDate::from_ymd_opt(2026, 6, 15).unwrap()),
                end_date: CalendarDate(NaiveDate::from_ymd_opt(2026, 6, 15).unwrap()),
                kind: CalendarExceptionKind::NonWorking,
                intervals: Vec::new(),
                reason: Some("Tatil".to_string()),
            },
            CalendarException {
                start_date: CalendarDate(NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()),
                end_date: CalendarDate(NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()),
                kind: CalendarExceptionKind::Working,
                intervals: vec![WorkingInterval::new(tod(9, 0), tod(13, 0))],
                reason: Some("Hafta sonu mesaisi".to_string()),
            },
        ],
        time_zone: TimeZoneId::utc(),
        adapter_extensions: BTreeMap::new(),
    };

    let cal6 = Calendar {
        calendar_id: cal6_id.clone(),
        project_id: proj_id.clone(),
        name: "Saha 6 Gün".to_string(),
        calendar_type: CalendarType::Project,
        default_working_week: WorkingWeek::six_day_mon_sat(vec![WorkingInterval::new(
            tod(8, 0),
            tod(17, 0),
        )]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        time_zone: TimeZoneId::utc(),
        adapter_extensions: BTreeMap::new(),
    };

    let wbs = vec![
        WbsElement {
            wbs_id: wbs_root_id.clone(),
            project_id: proj_id.clone(),
            wbs_code: "KULE".to_string(),
            name: "Ana WBS".to_string(),
            parent_wbs_id: None,
            display_order: 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        WbsElement {
            wbs_id: wbs_sub_id.clone(),
            project_id: proj_id.clone(),
            wbs_code: "KABA".to_string(),
            name: "Kaba İnşaat Şantiyesi".to_string(),
            parent_wbs_id: Some(wbs_root_id),
            display_order: 2,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let a1_id = ActivityId::new("ACT-M100").unwrap();
    let a2_id = ActivityId::new("ACT-A1010").unwrap();
    let a3_id = ActivityId::new("ACT-A1020").unwrap();
    let a4_id = ActivityId::new("ACT-A1030").unwrap();
    let a5_id = ActivityId::new("ACT-M200").unwrap();

    let unknown_act_cost = || CostAmount::unknown_with_reason("Carried on TASKRSRC");

    let activities = vec![
        Activity {
            activity_id: a1_id.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(wbs_sub_id.clone()),
            activity_code: "M100".to_string(),
            name: "Proje Başlangıcı".to_string(),
            description: None,
            activity_type: ActivityType::StartMilestone,
            status: ActivityStatus::Completed,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_seconds(0).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_seconds(0).unwrap()),
            actual_duration: Some(ScheduleDuration::from_seconds(0).unwrap()),
            percent_complete: Some(PercentComplete(ExactDecimal::from_i64(100))),
            planned_start: Some(dt(2026, 6, 1, 8, 0)),
            planned_finish: Some(dt(2026, 6, 1, 8, 0)),
            actual_start: Some(dt(2026, 6, 1, 8, 0)),
            actual_finish: Some(dt(2026, 6, 1, 8, 0)),
            calendar_id: Some(cal5_id.clone()),
            budgeted_cost: unknown_act_cost(),
            actual_cost: unknown_act_cost(),
            remaining_cost: unknown_act_cost(),
            cost_account_id: None,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: a2_id.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(wbs_sub_id.clone()),
            activity_code: "A1010".to_string(),
            name: "Temel Kazısı & İksa".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Physical,
            original_duration: ScheduleDuration::from_hours(24).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_hours(24).unwrap()),
            actual_duration: Some(ScheduleDuration::from_seconds(0).unwrap()),
            percent_complete: Some(PercentComplete(ExactDecimal::ZERO)),
            planned_start: Some(dt(2026, 6, 1, 8, 0)),
            planned_finish: Some(dt(2026, 6, 3, 17, 0)),
            actual_start: None,
            actual_finish: None,
            calendar_id: Some(cal5_id.clone()),
            budgeted_cost: unknown_act_cost(),
            actual_cost: unknown_act_cost(),
            remaining_cost: unknown_act_cost(),
            cost_account_id: None,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: a3_id.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(wbs_sub_id.clone()),
            activity_code: "A1020".to_string(),
            name: "Temel Betonu C30/37".to_string(),
            description: None,
            activity_type: ActivityType::TaskDependent,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Physical,
            original_duration: ScheduleDuration::from_seconds(16 * 3600 + 1800).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_seconds(16 * 3600 + 1800).unwrap()),
            actual_duration: None,
            percent_complete: Some(PercentComplete(ExactDecimal::ZERO)),
            planned_start: Some(dt(2026, 6, 4, 8, 0)),
            planned_finish: Some(dt(2026, 6, 5, 17, 0)),
            actual_start: None,
            actual_finish: None,
            calendar_id: Some(cal6_id.clone()),
            budgeted_cost: unknown_act_cost(),
            actual_cost: unknown_act_cost(),
            remaining_cost: unknown_act_cost(),
            cost_account_id: None,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: a4_id.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(wbs_sub_id.clone()),
            activity_code: "A1030".to_string(),
            name: "Kür ve Kalıp Sökümü".to_string(),
            description: None,
            activity_type: ActivityType::ResourceDependent,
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
            calendar_id: Some(cal5_id),
            budgeted_cost: unknown_act_cost(),
            actual_cost: unknown_act_cost(),
            remaining_cost: unknown_act_cost(),
            cost_account_id: None,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        },
        Activity {
            activity_id: a5_id.clone(),
            project_id: proj_id.clone(),
            wbs_id: Some(wbs_sub_id),
            activity_code: "M200".to_string(),
            name: "Temel İşleri Tamamlama".to_string(),
            description: None,
            activity_type: ActivityType::FinishMilestone,
            status: ActivityStatus::NotStarted,
            percent_complete_type: PercentCompleteType::Duration,
            original_duration: ScheduleDuration::from_seconds(0).unwrap(),
            remaining_duration: Some(ScheduleDuration::from_seconds(0).unwrap()),
            actual_duration: None,
            percent_complete: None,
            planned_start: None,
            planned_finish: Some(dt(2026, 6, 25, 17, 0)),
            actual_start: None,
            actual_finish: None,
            calendar_id: None,
            budgeted_cost: unknown_act_cost(),
            actual_cost: unknown_act_cost(),
            remaining_cost: unknown_act_cost(),
            cost_account_id: None,
            source_provenance: Some(SourceProvenance::default()),
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let dependencies = vec![
        Dependency {
            dependency_id: DependencyId::new("DEP-SS").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a1_id.clone(),
            successor_activity_id: a2_id.clone(),
            relationship_type: RelationshipType::Ss,
            lag: SignedDuration::from_seconds(0),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("DEP-FS-POS").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a2_id.clone(),
            successor_activity_id: a3_id.clone(),
            relationship_type: RelationshipType::Fs,
            lag: SignedDuration::from_hours(4).unwrap(),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("DEP-FF-NEG").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a3_id.clone(),
            successor_activity_id: a4_id.clone(),
            relationship_type: RelationshipType::Ff,
            lag: SignedDuration::from_hours(-2).unwrap(),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
        Dependency {
            dependency_id: DependencyId::new("DEP-SF").unwrap(),
            project_id: proj_id.clone(),
            predecessor_activity_id: a4_id,
            successor_activity_id: a5_id.clone(),
            relationship_type: RelationshipType::Sf,
            lag: SignedDuration::from_seconds(0),
            lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let r_labor = ResourceId::new("RSRC-EKIP").unwrap();
    let r_mat = ResourceId::new("RSRC-BETON").unwrap();
    let resources = vec![
        Resource {
            resource_id: r_labor.clone(),
            project_id: proj_id.clone(),
            resource_code: "KAZI-EKIP".to_string(),
            name: "Hafriyat İşçilik Ekibi".to_string(),
            description: None,
            resource_type: ResourceType::Labor,
            unit_of_measure: ResourceUnit::Hours,
            default_calendar_id: None,
            default_currency: Some(curr.clone()),
            unit_cost: CostAmount::unknown_with_reason("Unit cost intentionally left unknown"),
            adapter_extensions: BTreeMap::new(),
        },
        Resource {
            resource_id: r_mat.clone(),
            project_id: proj_id.clone(),
            resource_code: "BETON-C30".to_string(),
            name: "Hazır Beton C30/37".to_string(),
            description: Some("Pompalı".to_string()),
            resource_type: ResourceType::Material,
            unit_of_measure: ResourceUnit::CubicMeters,
            default_calendar_id: Some(cal6_id),
            default_currency: Some(curr.clone()),
            unit_cost: CostAmount::known(Money::new(
                ExactDecimal::parse("3250.50").unwrap(),
                curr.clone(),
            )),
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let resource_assignments = vec![
        // Explicit zero actual cost alongside unknown planned/remaining cost:
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("RA-1").unwrap(),
            project_id: proj_id.clone(),
            activity_id: a2_id,
            resource_id: r_labor,
            cost_account_id: None,
            unit_of_measure: ResourceUnit::Hours,
            planned_quantity: Some(ExactDecimal::from_i64(24)),
            actual_quantity: None,
            remaining_quantity: Some(ExactDecimal::from_i64(24)),
            planned_cost: CostAmount::unknown_with_reason("Rate not yet contracted"),
            actual_cost: CostAmount::known_zero(curr.clone()),
            remaining_cost: CostAmount::unknown_with_reason("Pending subcontract unit price"),
            adapter_extensions: BTreeMap::new(),
        },
        ResourceAssignment {
            resource_assignment_id: ResourceAssignmentId::new("RA-2").unwrap(),
            project_id: proj_id.clone(),
            activity_id: a3_id,
            resource_id: r_mat,
            cost_account_id: None,
            unit_of_measure: ResourceUnit::CubicMeters,
            planned_quantity: Some(ExactDecimal::from_i64(120)),
            actual_quantity: Some(ExactDecimal::ZERO),
            remaining_quantity: Some(ExactDecimal::from_i64(120)),
            planned_cost: CostAmount::known(Money::new(
                ExactDecimal::from_i64(390060),
                curr.clone(),
            )),
            actual_cost: CostAmount::known_zero(curr.clone()),
            remaining_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(390060), curr)),
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let constraints = vec![
        ScheduleConstraint {
            constraint_id: ConstraintId::new("CSTR-1").unwrap(),
            project_id: proj_id.clone(),
            scope: ConstraintScope::Activity(a1_id),
            constraint_type: ConstraintType::MandatoryStart,
            strength: ConstraintStrength::Hard,
            constraint_date: Some(dt(2026, 6, 1, 8, 0)),
            description: None,
            source: Some("cemp_test".to_string()),
            metadata: BTreeMap::new(),
        },
        ScheduleConstraint {
            constraint_id: ConstraintId::new("CSTR-2").unwrap(),
            project_id: proj_id,
            scope: ConstraintScope::Activity(a5_id),
            constraint_type: ConstraintType::FinishOnOrBefore,
            strength: ConstraintStrength::Hard,
            constraint_date: Some(dt(2026, 6, 25, 17, 0)),
            description: None,
            source: Some("cemp_test".to_string()),
            metadata: BTreeMap::new(),
        },
    ];

    let mut model = ScheduleModel::new(project);
    model.wbs = wbs;
    model.calendars = vec![cal5, cal6];
    model.activities = activities;
    model.dependencies = dependencies;
    model.resources = resources;
    model.resource_assignments = resource_assignments;
    model.constraints = constraints;
    model.authority_status = ScheduleAuthorityStatus::CalculationVerified;
    model.revision.schedule_revision = 3;
    model.revision.cemp_project_id = Some("CEMP-PROJ-99".to_string());
    let sha = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(sha);
    model
        .validate_strict()
        .expect("test model must validate cleanly");
    model
}

fn synthetic_strict_options(ver: PrimaveraExportVersion) -> XerExportOptions {
    XerExportOptions {
        target_version: ver.clone(),
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        template: Some(build_synthetic_test_xer_template(&ver)),
        ..Default::default()
    }
}

#[test]
fn xer_compatibility_gates_prevent_false_import_ready_certification() {
    let model = build_rich_canonical_model();

    // 1. Default strict mode without template blocks cleanly.
    let err_no_tpl = export_schedule_model_to_xer(&model, &XerExportOptions::default(), None, None)
        .expect_err("strict without template must block");
    match err_no_tpl {
        XerExportError::Blocked { diagnostics, .. } => {
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "XER_TEMPLATE_REQUIRED"));
        }
        other => panic!("unexpected error: {other}"),
    }

    // 2. Default RequireVerifiedNativeCompatibility blocks SyntheticTestTemplate.
    let mut strict_native_opts = XerExportOptions {
        compatibility_policy: CompatibilityGatePolicy::RequireVerifiedNativeCompatibility,
        template: Some(build_synthetic_test_xer_template(
            &PrimaveraExportVersion::P6R22_12,
        )),
        ..Default::default()
    };
    let err_synth = export_schedule_model_to_xer(&model, &strict_native_opts, None, None)
        .expect_err("synthetic template cannot pass RequireVerifiedNativeCompatibility");
    match err_synth {
        XerExportError::Blocked { diagnostics, .. } => {
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "XER_SYNTHETIC_TEMPLATE_NOT_IMPORT_READY"));
        }
        other => panic!("unexpected error: {other}"),
    }

    // 3. Even if caller labels a template GenuineVerifiedP6Template, proprietary P6 checksum is unverified offline.
    if let Some(ref mut tpl) = strict_native_opts.template {
        tpl.origin = XerTemplateOrigin::GenuineVerifiedP6Template;
    }
    let err_checksum = export_schedule_model_to_xer(&model, &strict_native_opts, None, None)
        .expect_err("ImportReady cannot pass offline without verified P6 checksum");
    match err_checksum {
        XerExportError::Blocked { diagnostics, .. } => {
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "XER_CHECKSUM_UNVERIFIED_OFFLINE"));
        }
        other => panic!("unexpected error: {other}"),
    }

    // 4. Preview mode succeeds without template and certifies PreviewDiagnosticOnly.
    let preview_opts = XerExportOptions {
        mode: PrimaveraExportMode::Preview,
        template: None,
        ..Default::default()
    };
    let preview_res = export_schedule_model_to_xer(&model, &preview_opts, None, None)
        .expect("preview mode must succeed without template");
    assert_eq!(
        preview_res.manifest.certification,
        ExportArtifactCertification::PreviewDiagnosticOnly
    );
}

#[test]
fn xer_template_integrity_version_mismatch_and_unsupported_version() {
    let model = build_rich_canonical_model();

    // Tampered SHA-256
    let mut bad_sha_tpl = build_synthetic_test_xer_template(&PrimaveraExportVersion::P6R22_12);
    bad_sha_tpl.expected_sha256 = "0".repeat(64);
    let err = export_schedule_model_to_xer(
        &model,
        &XerExportOptions {
            compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
            template: Some(bad_sha_tpl),
            ..Default::default()
        },
        None,
        None,
    )
    .expect_err("tampered template hash must fail");
    assert!(matches!(
        err,
        XerExportError::Template(XerTemplateError::Sha256Mismatch { .. })
    ));

    // Version mismatch (21.12 template passed while targeting 24.12)
    let tpl_21 = build_synthetic_test_xer_template(&PrimaveraExportVersion::P6R21_12);
    let err_ver = export_schedule_model_to_xer(
        &model,
        &XerExportOptions {
            target_version: PrimaveraExportVersion::P6R24_12,
            compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
            template: Some(tpl_21),
            ..Default::default()
        },
        None,
        None,
    )
    .expect_err("template version mismatch must fail cleanly");
    assert!(matches!(
        err_ver,
        XerExportError::Template(XerTemplateError::VersionMismatch { .. })
    ));

    // Unsupported version rejected without fallback
    let err_unsup = export_schedule_model_to_xer(
        &model,
        &XerExportOptions {
            target_version: PrimaveraExportVersion::parse_strict("99.1"),
            compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
            template: Some(build_synthetic_test_xer_template(
                &PrimaveraExportVersion::P6R22_12,
            )),
            ..Default::default()
        },
        None,
        None,
    )
    .expect_err("unsupported version must fail");
    assert!(matches!(
        err_unsup,
        XerExportError::Template(XerTemplateError::UnsupportedVersion(_))
    ));
}

#[test]
fn xer_full_round_trip_audit_unknown_vs_zero_and_determinism() {
    let model = build_rich_canonical_model();
    let opts1 = synthetic_strict_options(PrimaveraExportVersion::P6R23_12);

    let mut opts2 = opts1.clone();
    opts2.execution_metadata = ExportExecutionMetadata {
        exported_at: Some(TimestampUtc::from_ymd_hms(2026, 12, 1, 0, 0, 0).unwrap()),
    };

    let res1 = export_schedule_model_to_xer(&model, &opts1, None, None)
        .expect("strict synthetic export succeeds");
    let res2 =
        export_schedule_model_to_xer(&model, &opts2, None, None).expect("second export succeeds");

    // Certification and checksum policy must be completely honest
    assert_eq!(
        res1.manifest.certification,
        ExportArtifactCertification::StructurallyVerifiedSyntheticOnly
    );
    assert!(matches!(
        res1.manifest.checksum_status,
        P6ChecksumStatus::NotGeneratedUnverified { .. }
    ));
    assert!(res1.validation_report.syntax_well_formed);
    assert!(res1.validation_report.foreign_keys_verified);
    assert!(res1.validation_report.xer_round_trip_audited);
    assert!(!res1.validation_report.xsd_schema_validated);

    // Deterministic output bytes & manifest hash invariant across runtime execution metadata
    assert_eq!(res1.bytes, res2.bytes);
    assert_eq!(res1.manifest.output_sha256, res2.manifest.output_sha256);
    assert_eq!(
        res1.manifest.deterministic_manifest_sha256,
        res2.manifest.deterministic_manifest_sha256
    );
    assert!(res1.text_utf8.starts_with("ERMHDR\t23.12\t"));
    assert!(res1.text_utf8.ends_with("%E\n"));
    assert!(res1.text_utf8.contains("Yıldırım Kule A Blok İnşaatı"));

    // Parse & audit back via M7.5 pipeline
    let doc = parse_xer_bytes(&res1.bytes, &XerReadOptions::default())
        .expect("M7.5 parser reads exported XER");
    assert_eq!(doc.header.version, "23.12");

    // Verify every %R row column count matches its %F column header count
    for (name, table) in &doc.tables {
        for row in &table.rows {
            assert_eq!(
                row.raw_column_count,
                table.columns.len(),
                "table {} row {} column count mismatch",
                name,
                row.row_index
            );
        }
    }

    let mapped = read_and_map_xer_bytes(&res1.bytes, &XerReadOptions::default())
        .expect("M7.5 mapper reads exported XER");
    assert!(
        mapped.audit.is_valid,
        "M7.5 audit issues: {:?}",
        mapped.audit.issues
    );
    assert!(mapped.model.calculation_results.is_none());

    assert_eq!(mapped.model.wbs.len(), model.wbs.len());
    assert_eq!(mapped.model.calendars.len(), model.calendars.len());
    assert_eq!(mapped.model.activities.len(), model.activities.len());
    assert_eq!(mapped.model.dependencies.len(), model.dependencies.len());
    assert_eq!(mapped.model.resources.len(), model.resources.len());
    assert_eq!(
        mapped.model.resource_assignments.len(),
        model.resource_assignments.len()
    );
    assert_eq!(mapped.model.constraints.len(), model.constraints.len());

    // Multi-shift split + non-working holiday + working exception preserved
    let rt_cal5 = mapped
        .model
        .calendars
        .iter()
        .find(|c| c.name == "Standart 5 Gün Çift Vardiya")
        .unwrap();
    let mon_sched = rt_cal5
        .default_working_week
        .days
        .get(&Weekday::Monday)
        .unwrap();
    assert_eq!(mon_sched.intervals.len(), 2);
    assert_eq!(rt_cal5.exceptions.len(), 2);

    // 16.5 hours fractional duration & FS/SS/FF/SF + negative lag preserved
    let a3 = mapped
        .model
        .activities
        .iter()
        .find(|a| a.activity_code == "A1020")
        .unwrap();
    assert_eq!(a3.original_duration.ticks(), 16 * 3600 + 1800);

    let ff_neg = mapped
        .model
        .dependencies
        .iter()
        .find(|d| d.relationship_type == RelationshipType::Ff)
        .unwrap();
    assert_eq!(ff_neg.lag.ticks(), -2 * 3600);

    // Unknown cost vs Zero cost preserved explicitly
    let rt_labor = mapped
        .model
        .resources
        .iter()
        .find(|r| r.resource_code == "KAZI-EKIP")
        .unwrap();
    assert!(rt_labor.unit_cost.is_unknown());
    let ra_labor = mapped
        .model
        .resource_assignments
        .iter()
        .find(|ra| ra.resource_id == rt_labor.resource_id)
        .unwrap();
    assert!(ra_labor.planned_cost.is_unknown());
    assert!(ra_labor.actual_cost.is_known_zero());
}

#[test]
fn xer_template_project_isolation_p6_id_preservation_and_collision_reallocation() {
    // Template containing unrelated PROJECT 999, custom CURRTYPE column, and colliding ID = 1 on TASK
    let tpl_raw = concat!(
        "ERMHDR\t22.12\t2026-06-01\tP6\tuser\tDB\tUSD\n",
        "%T\tCURRTYPE\n",
        "%F\tcurr_id\tcurr_short_name\tcurr_symbol\tdecimal_digit_cnt\tbase_exch_rate\n",
        "%R\t1\tUSD\t$\t2\t1.0\n",
        "%R\t2\tTRY\t₺\t2\t32.5\n",
        "%T\tUMEASURE\n",
        "%F\tunit_id\tunit_abbrev\tunit_name\n",
        "%R\t10\thr\tHour\n",
        "%R\t11\tm3\tCubic Meter\n",
        "%T\tPROJECT\n",
        "%F\tproj_id\tproj_short_name\tproj_name\n",
        "%R\t999\tUNRELATED\tOther Confidential Project\n",
        "%T\tTASK\n",
        "%F\ttask_id\tproj_id\ttask_code\n",
        "%R\t1\t999\tOTHER-1\n",
        "%E\n"
    );
    let tpl_spec = XerTemplateSpec {
        raw_bytes: tpl_raw.as_bytes().to_vec(),
        expected_sha256: compute_xer_bytes_sha256(tpl_raw.as_bytes()),
        expected_version: PrimaveraExportVersion::P6R22_12,
        origin: XerTemplateOrigin::SyntheticTestTemplate,
        description: "Multi-project dirty template".to_string(),
    };

    let mut model = build_rich_canonical_model();
    // Claim original p6_task_id="1" on A1010 (collides with template TASK=1) and "500" on M100 (clean)
    model.activities[0]
        .adapter_extensions
        .entry("primavera_p6".to_string())
        .or_default()
        .insert("p6_task_id".to_string(), serde_json::json!("500"));
    model.activities[1]
        .adapter_extensions
        .entry("primavera_p6".to_string())
        .or_default()
        .insert("p6_task_id".to_string(), serde_json::json!("1"));
    model.revision.model_sha256 = Some(model.canonical_sha256().unwrap());

    let opts = XerExportOptions {
        target_version: PrimaveraExportVersion::P6R22_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        preserve_existing_p6_ids: true,
        template: Some(tpl_spec),
        ..Default::default()
    };

    let res =
        export_schedule_model_to_xer(&model, &opts, None, None).expect("export succeeds cleanly");

    // Unrelated project 999 must NOT appear in exported XER
    assert!(!res.text_utf8.contains("Other Confidential Project"));
    assert!(!res.text_utf8.contains("OTHER-1"));
    // Template CURRTYPE custom column preserved cleanly!
    assert!(res.text_utf8.contains("base_exch_rate"));

    // Verify P6 ID preservation for "500" and collision reallocation away from "1"
    let m100_map: &ExportIdMappingEntry = res
        .manifest
        .id_mapping
        .entries
        .iter()
        .find(|e| e.cemp_id == "ACT-M100")
        .unwrap();
    assert_eq!(m100_map.p6_internal_id, 500);
    assert_eq!(m100_map.origin, IdAllocationOrigin::PreservedOriginalP6);

    let a1010_map = res
        .manifest
        .id_mapping
        .entries
        .iter()
        .find(|e| e.cemp_id == "ACT-A1010")
        .unwrap();
    assert_ne!(a1010_map.p6_internal_id, 1);
    assert_eq!(a1010_map.origin, IdAllocationOrigin::AllocatedDeterministic);
    assert!(res
        .manifest
        .diagnostics
        .iter()
        .any(|d| d.code == "EXPORT_P6_ID_COLLISION_REALLOCATED"));
}

#[test]
fn xer_blocks_control_chars_unsupported_features_and_non_terminating_decimals() {
    let opts = synthetic_strict_options(PrimaveraExportVersion::P6R22_12);

    // 1. Raw tab in activity name blocked in Strict, sanitized in Preview
    let mut m_tab = build_rich_canonical_model();
    m_tab.activities[1].name = "Kazı\tSekmesi".to_string();
    m_tab.revision.model_sha256 = Some(m_tab.canonical_sha256().unwrap());
    let err_tab = export_schedule_model_to_xer(&m_tab, &opts, None, None).expect_err("tab blocked");
    match err_tab {
        XerExportError::Blocked { diagnostics, .. } => {
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "EXPORT_XER_CONTROL_CHAR_IN_FIELD"));
        }
        other => panic!("{other}"),
    }
    let mut prev_opts = opts.clone();
    prev_opts.mode = PrimaveraExportMode::Preview;
    let prev_res = export_schedule_model_to_xer(&m_tab, &prev_opts, None, None).unwrap();
    assert!(prev_res
        .manifest
        .diagnostics
        .iter()
        .any(|d| d.code == "XER_CONTROL_CHAR_NORMALIZED"));

    // 2. LagCalendarBasis::TwentyFourHour on non-zero lag blocked cleanly
    let mut m_lag = build_rich_canonical_model();
    m_lag.dependencies[1].lag_calendar_basis = LagCalendarBasis::TwentyFourHourCalendar;
    m_lag.revision.model_sha256 = Some(m_lag.canonical_sha256().unwrap());
    let err_lag =
        export_schedule_model_to_xer(&m_lag, &opts, None, None).expect_err("24h lag basis blocked");
    match err_lag {
        XerExportError::Blocked { diagnostics, .. } => {
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "EXPORT_UNSUPPORTED_LAG_CALENDAR_BASIS"));
        }
        other => panic!("{other}"),
    }

    // 3. Direct activity control cost without resource assignment blocked
    let mut m_cost = build_rich_canonical_model();
    m_cost.activities[3].budgeted_cost = CostAmount::known(Money::new(
        ExactDecimal::from_i64(5000),
        CurrencyCode::new("TRY").unwrap(),
    ));
    m_cost.revision.model_sha256 = Some(m_cost.canonical_sha256().unwrap());
    let err_cost = export_schedule_model_to_xer(&m_cost, &opts, None, None)
        .expect_err("direct activity cost blocked");
    match err_cost {
        XerExportError::Blocked { diagnostics, .. } => {
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "EXPORT_UNSUPPORTED_ACTIVITY_DIRECT_COST"));
        }
        other => panic!("{other}"),
    }

    // 4. Non-terminating 1/3h duration (1200s) flagged instead of silently rounded
    let mut m_dec = build_rich_canonical_model();
    m_dec.activities[1].original_duration = ScheduleDuration::from_seconds(1200).unwrap();
    m_dec.activities[1].remaining_duration = Some(ScheduleDuration::from_seconds(1200).unwrap());
    m_dec.revision.model_sha256 = Some(m_dec.canonical_sha256().unwrap());
    let err_dec =
        export_schedule_model_to_xer(&m_dec, &opts, None, None).expect_err("1/3h blocked");
    match err_dec {
        XerExportError::Blocked { diagnostics, .. } => {
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "EXPORT_NON_TERMINATING_DECIMAL_HOURS"));
        }
        other => panic!("{other}"),
    }
}

#[test]
fn xer_enforces_m74_human_review_and_revision_hash_gates() {
    let mut model = build_rich_canonical_model();
    // Mark one activity as extracted from a PDF source document
    let prov = SourceProvenance {
        source_document: Some("schedule_exam.pdf".to_string()),
        ..Default::default()
    };
    model.activities[1].source_provenance = Some(prov);
    let sha = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(sha.clone());

    let opts = synthetic_strict_options(PrimaveraExportVersion::P6R22_12);

    // 1. PDF-origin model without review is blocked by SourceAware / RequireHumanReview
    let err_no_rev = export_schedule_model_to_xer(&model, &opts, None, None)
        .expect_err("PDF-origin schedule without HumanReviewRecord must be blocked");
    match err_no_rev {
        XerExportError::Blocked { diagnostics, .. } => {
            assert!(diagnostics
                .iter()
                .any(|d| d.code == "EXPORT_ELIGIBILITY_BLOCKEDMISSINGREVIEW"));
        }
        other => panic!("{other}"),
    }

    // 2. Non-approving (Rejected) review record is blocked
    let bad_review = HumanReviewRecord {
        schema_version: HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
        review_id: HumanReviewId::new("REV-1").unwrap(),
        reviewer: ReviewerIdentity {
            reviewer_id: ReviewerId::new("eng-1").unwrap(),
            display_name: "Berkay".to_string(),
            role: Some("Planner".to_string()),
        },
        decision: ReviewDecision::Rejected,
        reviewed_at: TimestampUtc::from_ymd_hms(2026, 6, 1, 10, 0, 0).unwrap(),
        decision_rationale: Some("Rejected in test".to_string()),
        review_policy_version: "cemp.review_policy.v1".to_string(),
        bound_source_document_hashes: BTreeMap::new(),
        bound_extraction_batch_sha256: "0".repeat(64),
        bound_reviewed_model_sha256: sha.clone(),
        bound_project_id: model.project.project_id.clone(),
        bound_schedule_revision: model.revision.schedule_revision,
        field_decisions: Vec::new(),
    };
    assert!(export_schedule_model_to_xer(&model, &opts, None, Some(&bad_review)).is_err());

    // 3. Valid Approved review bound to exact revision & SHA passes cleanly
    let good_review = HumanReviewRecord {
        schema_version: HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
        review_id: HumanReviewId::new("REV-2").unwrap(),
        reviewer: ReviewerIdentity {
            reviewer_id: ReviewerId::new("eng-1").unwrap(),
            display_name: "Berkay".to_string(),
            role: Some("Senior Planner".to_string()),
        },
        decision: ReviewDecision::Approved,
        reviewed_at: TimestampUtc::from_ymd_hms(2026, 6, 1, 10, 5, 0).unwrap(),
        decision_rationale: None,
        review_policy_version: "cemp.review_policy.v1".to_string(),
        bound_source_document_hashes: BTreeMap::new(),
        bound_extraction_batch_sha256: "0".repeat(64),
        bound_reviewed_model_sha256: sha,
        bound_project_id: model.project.project_id.clone(),
        bound_schedule_revision: model.revision.schedule_revision,
        field_decisions: Vec::new(),
    };
    let res = export_schedule_model_to_xer(&model, &opts, None, Some(&good_review))
        .expect("approved review unblocks export");
    assert_eq!(res.manifest.human_review_id.as_deref(), Some("REV-2"));
    assert!(res.manifest.human_review_sha256.is_some());

    // 4. Modifying model invalidates the review binding (stale SHA/revision)!
    let mut modified = model.clone();
    modified.activities[1].name = "Mutated After Review".to_string();
    let new_sha = modified.canonical_sha256().unwrap();
    modified.revision.model_sha256 = Some(new_sha);
    assert!(export_schedule_model_to_xer(&modified, &opts, None, Some(&good_review)).is_err());

    // 5. Explicit RequireHumanReview policy blocks even non-PDF direct models without review
    let non_pdf = build_rich_canonical_model();
    let mut strict_rev_opts = opts;
    strict_rev_opts.authorization_policy = ExportAuthorizationPolicy::RequireHumanReview;
    assert!(export_schedule_model_to_xer(&non_pdf, &strict_rev_opts, None, None).is_err());
}

#[test]
fn xer_and_pmxml_round_trip_cost_accounts_activity_codes_udfs_and_baselines() {
    use cemp_primavera::{
        export_schedule_model_to_pmxml,
        p6_extensions::{
            read_p6_extension_field, write_p6_extension_field, PrimaveraActivityCodeAssignment,
            PrimaveraActivityCodeScope, PrimaveraActivityCodeType, PrimaveraActivityCodeValue,
            PrimaveraBaselineActivitySnapshot, PrimaveraBaselineSummary, PrimaveraUdfDataType,
            PrimaveraUdfDefinition, PrimaveraUdfTargetTable, PrimaveraUdfValue, EXT_ACTIVITY_CODES,
            EXT_ACTIVITY_CODE_TYPES, EXT_ACTIVITY_CODE_VALUES, EXT_BASELINE, EXT_UDFS,
            EXT_UDF_DEFINITIONS,
        },
        PmxmlExportOptions,
    };
    use cemp_schedule::{CostAccount, CostAccountId};

    let mut model = build_rich_canonical_model();
    let proj_id = model.project.project_id.clone();

    let ca_root_id = CostAccountId::new("CA-STRUCT").unwrap();
    let ca_child_id = CostAccountId::new("CA-REBAR").unwrap();
    model.cost_accounts = vec![
        CostAccount {
            cost_account_id: ca_root_id.clone(),
            project_id: proj_id.clone(),
            account_code: "STRUCT".to_string(),
            name: "Structural Works".to_string(),
            parent_cost_account_id: None,
            description: Some("Root structural cost account".to_string()),
            adapter_extensions: BTreeMap::new(),
        },
        CostAccount {
            cost_account_id: ca_child_id.clone(),
            project_id: proj_id.clone(),
            account_code: "REBAR".to_string(),
            name: "Reinforcement Steel".to_string(),
            parent_cost_account_id: Some(ca_root_id.clone()),
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];
    model.activities[1].cost_account_id = Some(ca_child_id.clone());
    model.resource_assignments[0].cost_account_id = Some(ca_child_id.clone());

    let code_types = vec![PrimaveraActivityCodeType {
        code_type_id: "CT-PHASE".to_string(),
        p6_actv_code_type_id: Some("10".to_string()),
        name: "Construction Phase".to_string(),
        scope: PrimaveraActivityCodeScope::Project,
        short_len: 12,
        seq_num: 1,
    }];
    let code_values = vec![PrimaveraActivityCodeValue {
        code_value_id: "CV-SUB".to_string(),
        p6_actv_code_id: Some("101".to_string()),
        code_type_id: "CT-PHASE".to_string(),
        parent_code_value_id: None,
        short_name: "SUB".to_string(),
        name: "Substructure".to_string(),
        seq_num: 1,
    }];
    write_p6_extension_field(
        &mut model.adapter_extensions,
        EXT_ACTIVITY_CODE_TYPES,
        &code_types,
    )
    .unwrap();
    write_p6_extension_field(
        &mut model.adapter_extensions,
        EXT_ACTIVITY_CODE_VALUES,
        &code_values,
    )
    .unwrap();
    write_p6_extension_field(
        &mut model.activities[1].adapter_extensions,
        EXT_ACTIVITY_CODES,
        &vec![PrimaveraActivityCodeAssignment {
            code_type_id: "CT-PHASE".to_string(),
            code_value_id: "CV-SUB".to_string(),
            type_name: None,
            short_name: None,
            name: None,
        }],
    )
    .unwrap();

    let udf_defs = vec![PrimaveraUdfDefinition {
        udf_type_id: "UDF-SECTOR".to_string(),
        p6_udf_type_id: Some("77".to_string()),
        table: PrimaveraUdfTargetTable::Task,
        name: "SectorCode".to_string(),
        label: "Building Sector".to_string(),
        data_type: PrimaveraUdfDataType::Text,
        super_flag: false,
    }];
    write_p6_extension_field(
        &mut model.adapter_extensions,
        EXT_UDF_DEFINITIONS,
        &udf_defs,
    )
    .unwrap();
    write_p6_extension_field(
        &mut model.activities[1].adapter_extensions,
        EXT_UDFS,
        &vec![PrimaveraUdfValue {
            udf_type_id: "UDF-SECTOR".to_string(),
            text_value: Some("ZONE-A1".to_string()),
            number_value: None,
            date_value: None,
            code_id: None,
        }],
    )
    .unwrap();

    let baseline = PrimaveraBaselineSummary {
        baseline_id: "BL-01".to_string(),
        p6_baseline_proj_id: Some("999".to_string()),
        short_name: "KULE-A-BL1".to_string(),
        name: "Yıldırım Kule Baseline 1".to_string(),
        baseline_type: Some("Project Baseline".to_string()),
        is_embedded_in_source: true,
        data_date: Some("2026-06-01 08:00".to_string()),
        planned_start: Some("2026-06-01 08:00".to_string()),
        planned_finish: Some("2026-06-28 17:00".to_string()),
        activities: vec![PrimaveraBaselineActivitySnapshot {
            activity_code: model.activities[1].activity_code.clone(),
            name: model.activities[1].name.clone(),
            p6_task_id: Some("9001".to_string()),
            planned_start: Some("2026-06-02 08:00".to_string()),
            planned_finish: Some("2026-06-05 17:00".to_string()),
            planned_duration_hours: Some(ExactDecimal::from_i64(24)),
            actual_start: None,
            actual_finish: None,
        }],
    };
    write_p6_extension_field(&mut model.adapter_extensions, EXT_BASELINE, &baseline).unwrap();
    model.revision.model_sha256 = Some(model.canonical_sha256().unwrap());

    // 1. Export to XER (25.12 synthetic profile) and re-import strictly selecting main project ID.
    let opts = synthetic_strict_options(PrimaveraExportVersion::P6R25_12);
    let xer_res = export_schedule_model_to_xer(&model, &opts, None, None)
        .expect("XER export with cost accounts, activity codes, UDFs, and baseline succeeds");
    assert_eq!(xer_res.manifest.entity_counts.cost_account_count, 2);
    assert_eq!(xer_res.manifest.entity_counts.activity_code_type_count, 1);
    assert_eq!(xer_res.manifest.entity_counts.activity_code_value_count, 1);
    assert_eq!(
        xer_res
            .manifest
            .entity_counts
            .activity_code_assignment_count,
        1
    );
    assert_eq!(xer_res.manifest.entity_counts.udf_type_count, 1);
    assert_eq!(xer_res.manifest.entity_counts.udf_value_count, 1);
    assert_eq!(xer_res.manifest.entity_counts.baseline_activity_count, 1);
    assert!(xer_res.text_utf8.contains("%T\tACCOUNT"));
    assert!(xer_res.text_utf8.contains("%T\tACTVTYPE"));
    assert!(xer_res.text_utf8.contains("%T\tTASKACTV"));
    assert!(xer_res.text_utf8.contains("%T\tUDFTYPE"));
    assert!(xer_res.text_utf8.contains("%T\tUDFVALUE"));

    let main_p6_proj_id = xer_res
        .manifest
        .id_mapping
        .entries
        .iter()
        .find(|e| e.entity_type == "Project")
        .unwrap()
        .p6_internal_id
        .to_string();

    let read_opts = XerReadOptions {
        selected_project_id: Some(main_p6_proj_id),
        ..Default::default()
    };
    let rt = read_and_map_xer_bytes(&xer_res.bytes, &read_opts)
        .expect("re-importing exported XER selects primary project cleanly");
    assert!(
        rt.audit.is_valid,
        "re-imported audit must be clean: {:?}",
        rt.audit.issues
    );
    assert_eq!(rt.model.cost_accounts.len(), 2);
    assert_eq!(
        rt.model.cost_accounts[1].parent_cost_account_id,
        Some(rt.model.cost_accounts[0].cost_account_id.clone())
    );
    let rt_act = rt
        .model
        .activities
        .iter()
        .find(|a| a.activity_code == model.activities[1].activity_code)
        .unwrap();
    assert!(rt_act.cost_account_id.is_some());
    assert!(rt.model.resource_assignments[0].cost_account_id.is_some());

    let rt_codes: Vec<PrimaveraActivityCodeAssignment> =
        read_p6_extension_field(&rt_act.adapter_extensions, EXT_ACTIVITY_CODES)
            .unwrap()
            .unwrap();
    assert_eq!(rt_codes.len(), 1);
    assert_eq!(rt_codes[0].short_name.as_deref(), Some("SUB"));

    let rt_udfs: Vec<PrimaveraUdfValue> =
        read_p6_extension_field(&rt_act.adapter_extensions, EXT_UDFS)
            .unwrap()
            .unwrap();
    assert_eq!(rt_udfs.len(), 1);
    assert_eq!(rt_udfs[0].text_value.as_deref(), Some("ZONE-A1"));

    let rt_bl: PrimaveraBaselineSummary =
        read_p6_extension_field(&rt.model.adapter_extensions, EXT_BASELINE)
            .unwrap()
            .unwrap();
    assert_eq!(rt_bl.activities.len(), 1);
    assert_eq!(
        rt_bl.activities[0].activity_code,
        model.activities[1].activity_code
    );

    // 2. Export same model to PMXML and verify native Oracle tags & entity count parity.
    let pmxml_opts = PmxmlExportOptions {
        target_version: PrimaveraExportVersion::P6R25_12,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        ..Default::default()
    };
    let pmxml_res = export_schedule_model_to_pmxml(&model, &pmxml_opts, None, None)
        .expect("PMXML export with full P6 extensions succeeds");
    assert_eq!(
        pmxml_res.manifest.entity_counts.cost_account_count,
        xer_res.manifest.entity_counts.cost_account_count
    );
    assert_eq!(
        pmxml_res.manifest.entity_counts.activity_code_type_count,
        xer_res.manifest.entity_counts.activity_code_type_count
    );
    assert_eq!(
        pmxml_res.manifest.entity_counts.activity_code_value_count,
        xer_res.manifest.entity_counts.activity_code_value_count
    );
    assert_eq!(
        pmxml_res
            .manifest
            .entity_counts
            .activity_code_assignment_count,
        xer_res
            .manifest
            .entity_counts
            .activity_code_assignment_count
    );
    assert_eq!(
        pmxml_res.manifest.entity_counts.udf_type_count,
        xer_res.manifest.entity_counts.udf_type_count
    );
    assert_eq!(
        pmxml_res.manifest.entity_counts.udf_value_count,
        xer_res.manifest.entity_counts.udf_value_count
    );
    assert_eq!(
        pmxml_res.manifest.entity_counts.baseline_activity_count,
        xer_res.manifest.entity_counts.baseline_activity_count
    );
    assert!(pmxml_res.text_utf8.contains("<CostAccount>"));
    assert!(pmxml_res.text_utf8.contains("<CostAccountObjectId>"));
    assert!(pmxml_res.text_utf8.contains("<ActivityCodeType>"));
    assert!(pmxml_res.text_utf8.contains("<ActivityCode>"));
    assert!(pmxml_res.text_utf8.contains("<UDFType>"));
    assert!(pmxml_res.text_utf8.contains("<UDF>"));
    assert!(pmxml_res.text_utf8.contains("<BaselineProject>"));
    assert!(pmxml_res
        .text_utf8
        .contains("<CurrentBaselineProjectObjectId>"));
}

#[test]
fn xer_emits_p6_importable_ermhdr_project_obs_fintmpl_schedoptions_and_calendar_exceptions() {
    let model = build_rich_canonical_model();
    let opts = XerExportOptions {
        target_version: PrimaveraExportVersion::P6R25_12,
        mode: PrimaveraExportMode::Preview,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        ..Default::default()
    };
    let res = export_schedule_model_to_xer(&model, &opts, None, None)
        .expect("P6R25_12 XER export succeeds");

    let first_line = res.text_utf8.lines().next().expect("ERMHDR line");
    let ermhdr_cols: Vec<&str> = first_line.split('\t').collect();
    assert_eq!(ermhdr_cols.len(), 9, "P6 requires 9-column ERMHDR");
    assert_eq!(ermhdr_cols[0], "ERMHDR");
    assert_eq!(ermhdr_cols[1], "25.12");
    assert_eq!(ermhdr_cols[3], "Project");

    assert!(res.text_utf8.contains("%T\tFINTMPL\n"));
    assert!(res.text_utf8.contains("%T\tOBS\n"));
    assert!(res.text_utf8.contains("%T\tSCHEDOPTIONS\n"));

    let doc = parse_xer_bytes(&res.bytes, &XerReadOptions::default()).expect("parse exported XER");
    let proj_row = &doc.table("PROJECT").expect("PROJECT table").rows[0];
    assert_eq!(proj_row.get("export_flag"), Some("Y"));
    assert_eq!(proj_row.get("project_flag"), Some("Y"));
    assert_eq!(proj_row.get("fy_start_month_num"), Some("1"));
    assert_eq!(proj_row.get("loaded_scope_level"), Some("7"));
    assert_eq!(proj_row.get("fintmpl_id"), Some("1"));
    assert!(proj_row.get("guid").is_some_and(|g| !g.is_empty()));

    let wbs_row = &doc.table("PROJWBS").expect("PROJWBS table").rows[0];
    assert_eq!(wbs_row.get("obs_id"), Some("540"));
    assert!(wbs_row.get("guid").is_some_and(|g| !g.is_empty()));

    let curr_tbl = doc.table("CURRTYPE").expect("CURRTYPE table");
    assert!(curr_tbl.columns.contains(&"base_exch_rate".to_string()));
    assert!(curr_tbl.columns.contains(&"decimal_symbol".to_string()));

    let cal_row = &doc.table("CALENDAR").expect("CALENDAR table").rows[0];
    let clndr_data = cal_row.get("clndr_data").expect("clndr_data");
    assert!(
        clndr_data.contains("(0||0(d|"),
        "expected native P6 exception syntax (0||0(d|<serial>)()), got: {clndr_data}"
    );
    assert!(
        !clndr_data.contains("(0||0|d|"),
        "must not emit broken (0||0|d|...) syntax: {clndr_data}"
    );
    assert!(
        clndr_data.contains("(0||VIEW(ShowTotal|N)())"),
        "expected P6 25 VIEW(ShowTotal|N)() sibling in clndr_data, got: {clndr_data}"
    );
}

#[test]
fn p6_25_12_real_world_findings_cp1254_csmsoa_maxqty_currtype_and_0x7f_calendar() {
    let mut model = build_rich_canonical_model();
    model.project.name = "Çelik Depo - Carı Şantiyesi".to_string();
    model.activities[1].name = "Kazı ve Bağ Kirişleri".to_string();

    // Finding 4: StartOnOrAfter exports as CS_MSOA and round-trips cleanly.
    let cstr = model
        .constraints
        .first_mut()
        .expect("at least one constraint in rich model");
    cstr.constraint_type = ConstraintType::StartOnOrAfter;
    let cstr_act_id = match &cstr.scope {
        ConstraintScope::Activity(aid) => aid.clone(),
        other => panic!("expected Activity constraint scope, got {other:?}"),
    };
    let expected_cstr_code = model
        .activities
        .iter()
        .find(|a| a.activity_id == cstr_act_id)
        .unwrap()
        .activity_code
        .clone();

    // Finding 5: RSRCRATE.max_qty_per_hr exported & round-tripped from adapter_extensions.
    model.resources[0]
        .adapter_extensions
        .entry("primavera_p6".to_string())
        .or_default()
        .insert("max_qty_per_hr".to_string(), serde_json::json!("3"));

    model.revision.model_sha256 = Some(model.canonical_sha256().unwrap());

    // Findings 1 & 2: Export with CP1254 + synthetic P6 25.12 template (full CURRTYPE schema).
    let mut opts = synthetic_strict_options(PrimaveraExportVersion::P6R25_12);
    opts.encoding = cemp_primavera::XerEncoding::Windows1254;

    let res = export_schedule_model_to_xer(&model, &opts, None, None)
        .expect("P6 25.12 CP1254 XER export succeeds");
    assert!(res.validation_report.syntax_well_formed);
    assert!(res.validation_report.foreign_keys_verified);
    assert!(res.validation_report.xer_round_trip_audited);
    assert!(!res.bytes.starts_with(&[0xEF, 0xBB, 0xBF]));

    let read_cp1254 = XerReadOptions {
        encoding: cemp_primavera::XerEncoding::Windows1254,
        ..Default::default()
    };
    let doc = parse_xer_bytes(&res.bytes, &read_cp1254).expect("CP1254 XER parses cleanly");
    assert_eq!(
        doc.detected_encoding,
        cemp_primavera::DetectedEncoding::Windows1254Explicit
    );

    // Check CURRTYPE decimal_symbol & digit_group_symbol
    let curr_tbl = doc.table("CURRTYPE").unwrap();
    assert!(curr_tbl.columns.contains(&"decimal_symbol".to_string()));
    assert!(curr_tbl.columns.contains(&"digit_group_symbol".to_string()));
    assert_eq!(curr_tbl.rows[0].get("decimal_symbol"), Some("."));
    assert_eq!(curr_tbl.rows[0].get("digit_group_symbol"), Some(","));

    // Check CS_MSOA on TASK
    let task_tbl = doc.table("TASK").unwrap();
    assert!(task_tbl
        .rows
        .iter()
        .any(|r| r.get("cstr_type") == Some("CS_MSOA")));

    // Check RSRCRATE.max_qty_per_hr
    let rate_tbl = doc.table("RSRCRATE").unwrap();
    assert!(rate_tbl.columns.contains(&"max_qty_per_hr".to_string()));
    assert!(rate_tbl
        .rows
        .iter()
        .any(|r| r.get("max_qty_per_hr") == Some("3")));

    // Round-trip via map_xer_to_schedule_model
    let mapped = cemp_primavera::map_xer_to_schedule_model(&doc, &read_cp1254)
        .expect("map_xer_to_schedule_model succeeds");
    assert_eq!(mapped.model.project.name, "Çelik Depo - Carı Şantiyesi");
    assert!(mapped.model.constraints.iter().any(|c| {
        c.constraint_type == ConstraintType::StartOnOrAfter
            && matches!(&c.scope, ConstraintScope::Activity(aid) if mapped
                .model
                .activities
                .iter()
                .any(|a| &a.activity_id == aid && a.activity_code == expected_cstr_code))
    }));
    assert!(mapped.model.resources.iter().any(|r| {
        r.resource_code == model.resources[0].resource_code
            && r.adapter_extensions
                .get("primavera_p6")
                .and_then(|m| m.get("max_qty_per_hr"))
                .and_then(|v| v.as_str())
                == Some("3")
    }));

    // Finding 3: P6 25.12 0x7F-delimited clndr_data with VIEW(ShowTotal|N)() parses cleanly.
    let p6_25_xer = concat!(
        "ERMHDR\t25.12\t2026-11-20\tProject\tADMIN\tDB\tUSD\n",
        "%T\tCURRTYPE\n",
        "%F\tcurr_id\tcurr_short_name\tcurr_symbol\tdecimal_digit_cnt\tdecimal_symbol\tdigit_group_symbol\n",
        "%R\t1\tUSD\t$\t2\t.\t,\n",
        "%T\tCALENDAR\n",
        "%F\tclndr_id\tdefault_flag\tclndr_name\tproj_id\tbase_clndr_id\tclndr_type\tday_hr_cnt\tweek_hr_cnt\tmonth_hr_cnt\tyear_hr_cnt\trsrc_private\tclndr_data\n",
        "%R\t6610\tY\tMT-23050411020\t10\t\tCA_Project\t8\t40\t173.36\t2080\tN\t(0||CalendarData()(\x7f  (0||DaysOfWeek()(\x7f    (0||1()())\x7f    (0||2()((0||0(s|08:00|f|16:00)())))\x7f    (0||3()((0||0(s|08:00|f|16:00)())))\x7f    (0||4()((0||0(s|08:00|f|16:00)())))\x7f    (0||5()((0||0(s|08:00|f|16:00)())))\x7f    (0||6()((0||0(s|08:00|f|16:00)())))\x7f    (0||7()())))\x7f  (0||VIEW(ShowTotal|N)())\x7f  (0||Exceptions()(\x7f    (0||0(d|46444)())))))
",
        "%T\tPROJECT\n",
        "%F\tproj_id\tproj_short_name\tclndr_id\tplan_start_date\tcurr_id\n",
        "%R\t10\tCE491\t6610\t2027-02-01 08:00\t1\n",
        "%T\tPROJWBS\n",
        "%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\tproj_node_flag\n",
        "%R\t100\t10\t\tCE491\tCE491\tY\n",
        "%T\tTASK\n",
        "%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\tremain_drtn_hr_cnt\ttarget_drtn_hr_cnt\tcstr_type\tcstr_date\n",
        "%R\t200\t10\t100\t6610\tA1150\tSaha\tTT_Task\tTK_NotStart\t16\t16\tCS_MSOA\t2027-04-28 08:00\n",
        "%E\n"
    );
    let read_default = XerReadOptions::default();
    let p6_doc = parse_xer_bytes(p6_25_xer.as_bytes(), &read_default)
        .expect("0x7F-delimited P6 25 XER parses");
    let p6_mapped = cemp_primavera::map_xer_to_schedule_model(&p6_doc, &read_default)
        .expect("P6 25 XER maps cleanly");
    assert_eq!(
        p6_mapped.model.calendars[0].exceptions.len(),
        1,
        "issues: {:?}, clndr_data={:?}",
        p6_mapped.audit.issues,
        p6_doc.table("CALENDAR").unwrap().rows[0].get("clndr_data")
    );
    assert_eq!(
        p6_mapped.model.constraints[0].constraint_type,
        ConstraintType::StartOnOrAfter
    );
}
