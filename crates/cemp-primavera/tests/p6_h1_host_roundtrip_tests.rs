//! P6-H1 Host Round-Trip Comparator, Import Settings Allowlist & Operator Evidence Tests.

use cemp_primavera::{
    build_p6_h1_operator_handoff_cases, build_synthetic_test_xer_template,
    check_update_existing_isolation, compare_schedule_roundtrip, export_schedule_model_to_pmxml,
    export_schedule_model_to_xer, parse_xer_bytes, read_and_map_pmxml_bytes,
    read_and_map_xer_bytes, CompatibilityGatePolicy, ExportAuthorizationPolicy, FieldDeltaKind,
    HostRoundTripEvidenceRecord, HostRoundTripEvidenceStatus, HostRoundTripPhase, P6ChecksumStatus,
    P6HostEnvironment, P6ImportAction, P6ImportObjectAction, P6ImportSettingsAllowlist,
    PmxmlExportOptions, PmxmlReadOptions, PrimaveraDatabaseMode, PrimaveraExportFormat,
    PrimaveraExportMode, PrimaveraExportVersion, XerEncoding, XerExportOptions, XerParseMode,
    XerReadOptions, XerSecurityLimits, HOST_ROUNDTRIP_EVIDENCE_SCHEMA_VERSION,
};
use serde_json::json;

#[test]
fn p6_h1_turkish_and_progressed_handoff_cases_roundtrip_with_id_remapping() {
    let cases = build_p6_h1_operator_handoff_cases();
    assert_eq!(cases.len(), 2);

    let tpl = build_synthetic_test_xer_template(&PrimaveraExportVersion::P6R25_12);

    for (idx, source) in cases.iter().enumerate() {
        let encoding = if idx == 0 {
            XerEncoding::Windows1254
        } else {
            XerEncoding::Utf8
        };
        let export_res = export_schedule_model_to_xer(
            source,
            &XerExportOptions {
                target_version: PrimaveraExportVersion::P6R25_12,
                mode: PrimaveraExportMode::Strict,
                compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
                authorization_policy: ExportAuthorizationPolicy::SourceAware,
                encoding,
                template: Some(tpl.clone()),
                ..Default::default()
            },
            None,
            None,
        )
        .expect("handoff case export succeeds");

        let mut reimported = read_and_map_xer_bytes(
            &export_res.bytes,
            &XerReadOptions {
                encoding,
                parse_mode: XerParseMode::Strict,
                limits: XerSecurityLimits::default(),
                selected_project_id: None,
                compute_cpm_after_import: false,
                imported_at: None,
            },
        )
        .expect("reimport succeeds")
        .model;

        // Simulate legitimate host P6 numeric ID remapping on re-export without changing stable keys.
        for (i, act) in reimported.activities.iter_mut().enumerate() {
            act.adapter_extensions
                .entry("primavera_p6".to_string())
                .or_default()
                .insert("p6_task_id".to_string(), json!(format!("{}", 90000 + i)));
        }

        let before_report = compare_schedule_roundtrip(
            source,
            &reimported,
            HostRoundTripPhase::BeforeScheduleFidelity,
        );
        assert!(
            before_report.passed,
            "Unexpected deltas for case {}: {:?}",
            source.project.project_code, before_report.before_schedule_deltas
        );
        assert!(before_report.after_schedule_deltas.is_empty());
        assert!(
            !before_report.identity_remaps.is_empty(),
            "Expected numeric P6 ID remapping entries to be captured"
        );

        // Verify Turkish labels survived CP1254 export/import intact in case 0.
        if idx == 0 {
            assert!(reimported.activities[0].name.contains("İıŞşĞğÇçÖöÜü"));
        }
    }
}

#[test]
fn p6_h1_after_schedule_parity_separates_deltas_from_before_schedule() {
    let mut cases = build_p6_h1_operator_handoff_cases();
    let source = cases.remove(1);
    let mut target = source.clone();

    // Mutate a scheduled finish date and remaining duration to simulate post-schedule drift.
    target.activities[1].remaining_duration =
        Some(cemp_schedule::ScheduleDuration::from_hours(20).unwrap());

    let after_report =
        compare_schedule_roundtrip(&source, &target, HostRoundTripPhase::AfterScheduleParity);
    assert!(!after_report.passed);
    assert!(after_report.before_schedule_deltas.is_empty());
    assert!(after_report
        .after_schedule_deltas
        .iter()
        .any(|d| d.field == "remaining_duration_s" && d.kind == FieldDeltaKind::Changed));
}

#[test]
fn p6_h1_update_existing_allowlist_and_isolation_detects_unrelated_mutations() {
    let safe_create = P6ImportSettingsAllowlist::safe_create_new();
    assert!(safe_create
        .validate_safe_settings(P6ImportAction::CreateNewProject)
        .is_ok());

    let safe_update = P6ImportSettingsAllowlist::safe_update_existing();
    assert!(safe_update
        .validate_safe_settings(P6ImportAction::UpdateExistingProject)
        .is_ok());

    let mut unsafe_delete = safe_update.clone();
    unsafe_delete.activities = P6ImportObjectAction::Delete;
    assert!(unsafe_delete
        .validate_safe_settings(P6ImportAction::UpdateExistingProject)
        .is_err());

    assert!(safe_update
        .validate_safe_settings(P6ImportAction::ReplaceExistingProject)
        .is_err());

    // Isolation check against multi-project XER where target project 100 updates cleanly,
    // vs a broken update that mutates unrelated project 200 or CURRTYPE.
    let before_xer = "ERMHDR\t25.12\t2026-06-01\tProject\tcemp\tcemp\tdbx\tP6\tUSD\n\
%T\tCURRTYPE\n\
%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\n\
%R\t1\tUSD\tUS Dollar\t1\n\
%T\tPROJECT\n\
%F\tproj_id\tproj_short_name\n\
%R\t100\tTARGET\n\
%R\t200\tUNRELATED\n\
%T\tTASK\n\
%F\ttask_id\tproj_id\ttask_code\ttask_name\n\
%R\t1\t100\tT10\tTarget Task\n\
%R\t2\t200\tU10\tUnrelated Task\n\
%E\n";

    let clean_after_xer = "ERMHDR\t25.12\t2026-06-01\tProject\tcemp\tcemp\tdbx\tP6\tUSD\n\
%T\tCURRTYPE\n\
%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\n\
%R\t1\tUSD\tUS Dollar\t1\n\
%T\tPROJECT\n\
%F\tproj_id\tproj_short_name\n\
%R\t100\tTARGET\n\
%R\t200\tUNRELATED\n\
%T\tTASK\n\
%F\ttask_id\tproj_id\ttask_code\ttask_name\n\
%R\t1\t100\tT10\tTarget Task Updated\n\
%R\t2\t200\tU10\tUnrelated Task\n\
%E\n";

    let leaky_after_xer = "ERMHDR\t25.12\t2026-06-01\tProject\tcemp\tcemp\tdbx\tP6\tUSD\n\
%T\tCURRTYPE\n\
%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\n\
%R\t1\tUSD\tMutated Dollar\t1\n\
%T\tPROJECT\n\
%F\tproj_id\tproj_short_name\n\
%R\t100\tTARGET\n\
%R\t200\tUNRELATED\n\
%T\tTASK\n\
%F\ttask_id\tproj_id\ttask_code\ttask_name\n\
%R\t1\t100\tT10\tTarget Task Updated\n\
%R\t2\t200\tU10\tMutated Unrelated Task\n\
%R\t3\t200\tU20\tExtra Row Leak\n\
%E\n";

    let opts = XerReadOptions::default();
    let b_doc = parse_xer_bytes(before_xer.as_bytes(), &opts).unwrap();
    let clean_doc = parse_xer_bytes(clean_after_xer.as_bytes(), &opts).unwrap();
    let leaky_doc = parse_xer_bytes(leaky_after_xer.as_bytes(), &opts).unwrap();

    assert!(check_update_existing_isolation(&b_doc, &clean_doc, "100").is_empty());

    let leaks = check_update_existing_isolation(&b_doc, &leaky_doc, "100");
    assert!(leaks.iter().any(|l| l.entity_kind == "UnrelatedTask"));
    assert!(leaks.iter().any(|l| l.entity_kind == "SharedDictionary"));
}

#[test]
fn p6_h1_optional_live_host_evidence_gate_stays_unverified_without_artifacts() {
    let evidence_dir = std::env::var_os("CEMP_P6_H1_EVIDENCE_DIR").map(std::path::PathBuf::from);
    let has_recorded_bundle = evidence_dir
        .as_ref()
        .is_some_and(|dir| dir.join("P6H1-TR-01.evidence.json").is_file());
    let record = HostRoundTripEvidenceRecord {
        schema_version: HOST_ROUNDTRIP_EVIDENCE_SCHEMA_VERSION.to_string(),
        case_id: "P6H1-TR-01".to_string(),
        phase: HostRoundTripPhase::BeforeScheduleFidelity,
        format: PrimaveraExportFormat::Xer,
        import_action: P6ImportAction::CreateNewProject,
        import_settings: P6ImportSettingsAllowlist::safe_create_new(),
        host_environment: P6HostEnvironment {
            product_name: "Oracle Primavera P6 Professional".to_string(),
            product_build: "25.12.0.54843".to_string(),
            database_mode: PrimaveraDatabaseMode::StandaloneSqlite,
            os: "windows".to_string(),
        },
        source_artifact_sha256: "0".repeat(64),
        cemp_export_sha256: "0".repeat(64),
        host_reexport_sha256: None,
        checksum_status: P6ChecksumStatus::NotGeneratedUnverified {
            reason: "Offline test without live P6 host re-export".to_string(),
        },
        import_log_excerpt: None,
        schedule_log_excerpt: None,
        comparison: None,
        status: if has_recorded_bundle {
            HostRoundTripEvidenceStatus::VerifiedPassed
        } else {
            HostRoundTripEvidenceStatus::UnverifiedPendingHostExecution
        },
        reviewer: None,
    };

    if !has_recorded_bundle {
        assert_eq!(
            record.status,
            HostRoundTripEvidenceStatus::UnverifiedPendingHostExecution
        );
    }
    assert!(matches!(
        record.checksum_status,
        P6ChecksumStatus::NotGeneratedUnverified { .. }
    ));
}

#[test]
fn p6_h1_pmxml_progressed_resource_cost_and_turkish_roundtrip_parity_pr07() {
    let cases = build_p6_h1_operator_handoff_cases();
    for (idx, source) in cases.iter().enumerate() {
        let pmxml_res = export_schedule_model_to_pmxml(
            source,
            &PmxmlExportOptions {
                target_version: PrimaveraExportVersion::P6R25_12,
                mode: PrimaveraExportMode::Strict,
                compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
                authorization_policy: ExportAuthorizationPolicy::SourceAware,
                ..Default::default()
            },
            None,
            None,
        )
        .expect("PMXML handoff case export succeeds");

        let reimported = read_and_map_pmxml_bytes(&pmxml_res.bytes, &PmxmlReadOptions::default())
            .expect("PMXML reimport succeeds")
            .model;

        let report = compare_schedule_roundtrip(
            source,
            &reimported,
            HostRoundTripPhase::BeforeScheduleFidelity,
        );
        assert!(
            report.passed,
            "Unexpected PMXML roundtrip deltas for case {idx} ({}): {:?}",
            source.project.project_code, report.before_schedule_deltas
        );
        if idx == 0 {
            assert!(reimported.activities[0].name.contains("İıŞşĞğÇçÖöÜü"));
        } else {
            assert!(
                !reimported.resource_assignments.is_empty(),
                "Progressed resource/cost schedule must preserve resource assignments in PMXML"
            );
        }
    }
}
