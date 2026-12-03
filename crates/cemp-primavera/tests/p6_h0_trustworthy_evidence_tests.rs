//! P6-H0 Trustworthy Capability Matrix, Honest XSD/Checksum Gates & Sanitized Fixture Corpus Tests.

use cemp_primavera::{
    build_sanitized_fixture_corpus, build_synthetic_test_xer_template, compute_xer_bytes_sha256,
    default_primavera_capability_matrix, evaluate_host_fixture_gate,
    export_schedule_model_to_pmxml, export_schedule_model_to_xer, read_and_map_xer_bytes,
    CompatibilityGatePolicy, ExportArtifactCertification, ExportAuthorizationPolicy, FixtureOrigin,
    P6ChecksumStatus, PmxmlExportError, PmxmlExportOptions, PmxmlSchemaSource,
    PmxmlXsdValidationEvidence, PrimaveraCapabilityOperation, PrimaveraDatabaseMode,
    PrimaveraEvidenceLevel, PrimaveraExportFormat, PrimaveraExportMode, PrimaveraExportVersion,
    XerEncoding, XerExportError, XerExportOptions, XerParseMode, XerReadOptions, XerSecurityLimits,
};
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId, CalendarType,
    CostAmount, CurrencyCode, LocalCalendarDateTime, PercentCompleteType, Project, ProjectId,
    ScheduleAuthorityStatus, ScheduleDateTime, ScheduleDuration, ScheduleMode, ScheduleModel,
    TimeOfDay, TimeZoneId, WbsElement, WbsId, WorkingInterval, WorkingWeek,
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

fn minimal_valid_model() -> ScheduleModel {
    let proj_id = ProjectId::new("PRJ-H0-01").unwrap();
    let cal_id = CalendarId::new("CAL-H0").unwrap();
    let wbs_id = WbsId::new("WBS-H0").unwrap();
    let act_id = ActivityId::new("ACT-H0-1").unwrap();
    let curr = CurrencyCode::new("USD").unwrap();

    let project = Project {
        project_id: proj_id.clone(),
        project_code: "P6H0".to_string(),
        name: "P6-H0 Gate Test Project".to_string(),
        description: None,
        project_start: Some(dt(2026, 8, 3, 8, 0)),
        planned_project_finish: Some(dt(2026, 8, 4, 17, 0)),
        data_date: Some(dt(2026, 8, 3, 8, 0)),
        default_calendar_id: Some(cal_id.clone()),
        base_currency: curr,
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let cal = Calendar {
        calendar_id: cal_id.clone(),
        project_id: proj_id.clone(),
        name: "Standard 5d".to_string(),
        calendar_type: CalendarType::Global,
        default_working_week: WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
            tod(8, 0),
            tod(17, 0),
        )]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        time_zone: TimeZoneId::utc(),
        adapter_extensions: BTreeMap::new(),
    };

    let wbs = vec![WbsElement {
        wbs_id: wbs_id.clone(),
        project_id: proj_id.clone(),
        wbs_code: "ROOT".to_string(),
        name: "Root WBS".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];

    let unknown_cost = || CostAmount::unknown_with_reason("Unpriced");

    let activities = vec![Activity {
        activity_id: act_id,
        project_id: proj_id,
        wbs_id: Some(wbs_id),
        activity_code: "A100".to_string(),
        name: "Mobilization".to_string(),
        description: None,
        activity_type: ActivityType::TaskDependent,
        status: ActivityStatus::NotStarted,
        percent_complete_type: PercentCompleteType::Duration,
        original_duration: ScheduleDuration::from_hours(16).unwrap(),
        remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
        actual_duration: None,
        percent_complete: None,
        planned_start: Some(dt(2026, 8, 3, 8, 0)),
        planned_finish: Some(dt(2026, 8, 4, 17, 0)),
        actual_start: None,
        actual_finish: None,
        calendar_id: Some(cal_id),
        budgeted_cost: unknown_cost(),
        actual_cost: unknown_cost(),
        remaining_cost: unknown_cost(),
        cost_account_id: None,
        source_provenance: None,
        adapter_extensions: BTreeMap::new(),
    }];

    let mut model = ScheduleModel::new(project);
    model.wbs = wbs;
    model.calendars = vec![cal];
    model.activities = activities;
    model.authority_status = ScheduleAuthorityStatus::ModelSchemaValidated;
    let sha = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(sha);
    model.validate_strict().unwrap();
    model
}

#[test]
fn p6_h0_metadata_only_xsd_hash_cannot_satisfy_strict_gate_or_set_xsd_validated() {
    let model = minimal_valid_model();

    let fake_xsd_opts = PmxmlExportOptions {
        target_version: PrimaveraExportVersion::P6R25_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::RequireVerifiedNativeCompatibility,
        authorization_policy: ExportAuthorizationPolicy::SourceAware,
        schema_source: PmxmlSchemaSource::VerifiedXsdSource {
            schema_version: "25.12".to_string(),
            xsd_sha256: "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef"
                .to_string(),
            description: "Caller-supplied unexecuted XSD hash claim".to_string(),
        },
        ..Default::default()
    };

    let err = export_schedule_model_to_pmxml(&model, &fake_xsd_opts, None, None)
        .expect_err("Metadata-only XSD hash claim must be rejected by strict native gate");
    match err {
        PmxmlExportError::Blocked {
            diagnostics,
            report,
            ..
        } => {
            assert!(!report.xsd_schema_validated);
            assert_eq!(report.certification, ExportArtifactCertification::Blocked);
            assert!(
                diagnostics
                    .iter()
                    .any(|d| d.code == "PMXML_XSD_NOT_EXECUTED"),
                "Expected PMXML_XSD_NOT_EXECUTED diagnostic, got: {diagnostics:?}"
            );
        }
        other => panic!("Unexpected error variant: {other}"),
    }

    // Even under AllowSyntheticProfileOnly, metadata-only VerifiedXsdSource leaves xsd_schema_validated=false.
    let synth_opts = PmxmlExportOptions {
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        ..fake_xsd_opts
    };
    let ok_res = export_schedule_model_to_pmxml(&model, &synth_opts, None, None).unwrap();
    assert!(!ok_res.validation_report.xsd_schema_validated);
    assert_eq!(
        ok_res.manifest.certification,
        ExportArtifactCertification::StructurallyVerifiedSyntheticOnly
    );

    // Mismatched XML SHA in ExecutedXsdValidation cannot satisfy xsd_schema_validated either.
    let mismatched_exec_opts = PmxmlExportOptions {
        target_version: PrimaveraExportVersion::P6R25_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::RequireVerifiedNativeCompatibility,
        authorization_policy: ExportAuthorizationPolicy::SourceAware,
        schema_source: PmxmlSchemaSource::ExecutedXsdValidation {
            evidence: PmxmlXsdValidationEvidence {
                xml_sha256: "0000000000000000000000000000000000000000000000000000000000000000"
                    .to_string(),
                xsd_bundle_sha256: "abcd1234".to_string(),
                validator_version: "test".to_string(),
                validated_ok: true,
                errors: Vec::new(),
            },
            description: "Mismatched hash".to_string(),
        },
        ..Default::default()
    };
    assert!(export_schedule_model_to_pmxml(&model, &mismatched_exec_opts, None, None).is_err());
}

#[test]
fn p6_h0_checksum_unverified_xer_never_claims_import_ready() {
    let model = minimal_valid_model();
    let tpl = build_synthetic_test_xer_template(&PrimaveraExportVersion::P6R25_12);

    let strict_opts = XerExportOptions {
        target_version: PrimaveraExportVersion::P6R25_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::RequireVerifiedNativeCompatibility,
        authorization_policy: ExportAuthorizationPolicy::SourceAware,
        template: Some(tpl.clone()),
        ..Default::default()
    };
    assert!(matches!(
        export_schedule_model_to_xer(&model, &strict_opts, None, None),
        Err(XerExportError::Blocked { .. })
    ));

    let synth_opts = XerExportOptions {
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        ..strict_opts
    };
    let res = export_schedule_model_to_xer(&model, &synth_opts, None, None).unwrap();
    assert_eq!(
        res.manifest.certification,
        ExportArtifactCertification::StructurallyVerifiedSyntheticOnly
    );
    assert!(matches!(
        res.manifest.checksum_status,
        P6ChecksumStatus::NotGeneratedUnverified { .. }
    ));
}

#[test]
fn p6_h0_capability_matrix_and_sanitized_fixture_corpus_are_truthful() {
    let matrix = default_primavera_capability_matrix();
    assert_eq!(matrix.desktop_capability_status(), "PARTIAL");
    assert!(!matrix.has_verified_xsd());
    assert!(!matrix.has_verified_host_import());
    assert!(!matrix.has_verified_host_reexport());

    assert!(matrix.cells.iter().any(|c| {
        c.format == Some(PrimaveraExportFormat::Xer)
            && c.operation == PrimaveraCapabilityOperation::XerReadAudit
            && c.evidence_level == PrimaveraEvidenceLevel::InternalValidation
    }));
    assert!(matrix.cells.iter().any(|c| {
        c.operation == PrimaveraCapabilityOperation::HostScheduleReexport
            && c.database_mode == PrimaveraDatabaseMode::StandaloneSqlite
            && c.evidence_level == PrimaveraEvidenceLevel::Unverified
    }));

    let corpus = build_sanitized_fixture_corpus();
    assert!(corpus.len() >= 6);
    for entry in &corpus {
        assert_eq!(entry.origin, FixtureOrigin::GeneratedSanitized);
        assert!(entry.redistributable);
        assert_eq!(entry.sha256, compute_xer_bytes_sha256(&entry.bytes));
    }

    // Verify CP1254 Turkish fixture decodes all 12 Turkish characters cleanly when explicitly selected.
    let cp1254_fixture = corpus
        .iter()
        .find(|e| e.fixture_id == "sanitized_cp1254_turkish")
        .unwrap();
    let read_res = read_and_map_xer_bytes(
        &cp1254_fixture.bytes,
        &XerReadOptions {
            encoding: XerEncoding::Windows1254,
            parse_mode: XerParseMode::Strict,
            limits: XerSecurityLimits::default(),
            selected_project_id: None,
            compute_cpm_after_import: false,
            imported_at: None,
        },
    )
    .unwrap();
    assert!(read_res.model.activities[0].name.contains("İıŞşĞğÇçÖöÜü"));

    // Verify UTF-8 BOM fixture succeeds under Auto.
    let bom_fixture = corpus
        .iter()
        .find(|e| e.fixture_id == "sanitized_utf8_with_bom")
        .unwrap();
    let bom_res = read_and_map_xer_bytes(&bom_fixture.bytes, &XerReadOptions::default()).unwrap();
    assert!(bom_res.model.activities[0].name.contains("İıŞşĞğÇçÖöÜü"));
}

#[test]
fn p6_h0_strict_host_fixture_gate_distinguishes_absent_genuine_exports() {
    let empty_dir = std::env::temp_dir().join(format!("cemp_h0_empty_host_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&empty_dir);
    std::fs::create_dir_all(&empty_dir).unwrap();

    // Non-strict mode skips with explicit reason and generated vs genuine counts.
    let non_strict = evaluate_host_fixture_gate(Some(&empty_dir), false);
    assert!(non_strict.passed);
    assert_eq!(non_strict.genuine_count, 0);
    assert!(non_strict.generated_count >= 6);
    assert_eq!(non_strict.skipped_count, non_strict.required_host_fixtures);
    assert!(!non_strict.skip_reasons.is_empty());

    // Strict mode fails when genuine host fixtures are absent.
    let strict_fail = evaluate_host_fixture_gate(Some(&empty_dir), true);
    assert!(!strict_fail.passed);
    assert_eq!(strict_fail.genuine_count, 0);

    let _ = std::fs::remove_dir_all(&empty_dir);
}
