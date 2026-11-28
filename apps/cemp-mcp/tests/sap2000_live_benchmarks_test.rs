use cemp_adapter_api::VerificationLevel;
use cemp_mcp::workers::runtime::PersistentWorkerSlot;
use cemp_mcp::workers::sap2000::locate_sap2000_worker_exe;
use cemp_mcp::workflows::sap2000::{
    handle_sap2000_analysis_preview_with_slot, handle_sap2000_analysis_provenance,
    handle_sap2000_analysis_run_with_slot, handle_sap2000_model_inspect_with_slot,
    handle_sap2000_results_extract_with_slot, Sap2000AnalysisPreviewParams,
    Sap2000AnalysisProvenanceParams, Sap2000AnalysisRunParams, Sap2000ModelInspectParams,
    Sap2000ResultsExtractParams,
};
use cemp_mcp::workflows::verification::{
    run_structural_verification_workflow, StructuralVerifyParams,
};
use cemp_structural::{
    GateStatus, HumanEngineeringReview, LoadingVerificationSpec, Sap2000UnitPreset,
    SolverExecutionEvidence, SolverLifecycleState, SupportReactionConvention,
    VerificationEvidenceContext,
};
use std::path::Path;

fn configure_test_signing_key() {
    #[cfg(debug_assertions)]
    cemp_project::security::set_test_approval_signing_key(Some(vec![0x42u8; 32]))
        .expect("set test signing key");
    #[cfg(not(debug_assertions))]
    std::env::set_var(
        "CEMP_APPROVAL_KEY",
        "4242424242424242424242424242424242424242424242424242424242424242",
    );
}

#[tokio::test]
async fn sap5_offline_mock_extract_provenance_and_verify_blocks_level7() {
    if locate_sap2000_worker_exe().is_none() {
        return;
    }

    let ws = tempfile::tempdir().expect("tempdir");
    let proj =
        cemp_project::Project::new("SAP5-OFFLINE-PROJ", cemp_project::UnitSystemPreset::SiMKn);
    proj.save_to_file(&ws.path().join("cemp_project.json"))
        .expect("save project");
    let manifest_path = ws.path().join("manifest.json");
    let manifest = cemp_project::ArtifactManifest::new(proj.id.clone(), proj.revision);
    manifest
        .save_atomically(&manifest_path)
        .expect("save manifest");

    let slot = PersistentWorkerSlot::new();
    let model_rel = "models/mock_cantilever.sdb";
    std::fs::create_dir_all(ws.path().join("models")).unwrap();
    std::fs::write(ws.path().join(model_rel), b"MOCK-SDB").unwrap();

    let inspect = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelInspectParams {
            model_file: model_rel.to_string(),
            unit_preset: Sap2000UnitPreset::KnMeterC,
            attach_to_running: false,
            process_id: None,
            include_model_data: true,
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock inspect");

    let ext_model: cemp_structural::ExtendedStructuralModel =
        serde_json::from_value(inspect["extended_model"].clone()).expect("ext_model");
    let model_json_rel = "models/mock_extended_model.json";
    std::fs::write(
        ws.path().join(model_json_rel),
        serde_json::to_vec_pretty(&ext_model).unwrap(),
    )
    .unwrap();

    let bundle_rel = "results/mock_bundle.json";
    let extract = handle_sap2000_results_extract_with_slot(
        ws.path(),
        &slot,
        &Sap2000ResultsExtractParams {
            model_file: model_rel.to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            load_combos: None,
            unit_preset: Sap2000UnitPreset::KnMeterC,
            include_mode_shapes: false,
            include_database_tables_cross_check: false,
            include_element_forces: true,
            expected_sdb_sha256: None,
            output_bundle_path: Some(bundle_rel.to_string()),
            project_id: Some(proj.id.clone()),
            project_revision: Some(proj.revision),
            name_map: None,
            target_group: None,
            detail_level: cemp_structural::Sap2000ResultsDetailLevel::Full,
            raw_output_path: None,
            top_critical_count: 10,
            tower_definitions: Vec::new(),
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock extract");
    assert_eq!(extract["is_mock_data"], true);

    let bundle_sha = extract["result_bundle_sha256"]
        .as_str()
        .unwrap()
        .to_string();
    let model_sha = ext_model.base.canonical_sha256().unwrap();

    let prov = handle_sap2000_analysis_provenance(
        ws.path(),
        &Sap2000AnalysisProvenanceParams {
            model_file: model_rel.to_string(),
            analysis_id: "SAP5-MOCK-1".to_string(),
            result_bundle_path: bundle_rel.to_string(),
            result_bundle_sha256: bundle_sha.clone(),
            solver_version: Some("26.2.0.3006".to_string()),
            api_version: Some("2.006".to_string()),
            model_sha256: Some(model_sha.clone()),
            load_case_ids: vec![1],
            load_combination_ids: vec![],
            analysis_type: Some("linear_static".to_string()),
        },
    )
    .expect("mock provenance");
    assert_eq!(prov["status"], "PROVENANCE_SEALED");

    let verify_rep = run_structural_verification_workflow(
        ws.path(),
        &StructuralVerifyParams {
            extended_model_file: Some(model_json_rel.to_string()),
            result_bundle_file: Some(bundle_rel.to_string()),
            project_file: Some("cemp_project.json".to_string()),
            manifest_file: Some("manifest.json".to_string()),
            context: VerificationEvidenceContext {
                baseline_level: VerificationLevel::WorkflowVerified,
                reaction_convention: SupportReactionConvention::ReactionOnStructure,
                solver_evidence: Some(SolverExecutionEvidence {
                    solver_run_id: "SAP5-MOCK-1".to_string(),
                    application: "CSI SAP2000".to_string(),
                    application_version: Some("26.2.0.3006".to_string()),
                    lifecycle_state: SolverLifecycleState::Completed,
                    is_fake_solver: true,
                    has_results: true,
                    solved_model_sha256: model_sha.clone(),
                    result_bundle_sha256: Some(bundle_sha.clone()),
                    result_archive_path: Some(bundle_rel.to_string()),
                    manifest_integrity_valid: Some(true),
                    manifest_freshness_current: Some(true),
                    executed_at_utc: None,
                }),
                human_review: Some(HumanEngineeringReview {
                    reviewer_name: "Reviewer".to_string(),
                    reviewer_credential: Some("PE".to_string()),
                    reviewed_model_sha256: model_sha,
                    reviewed_result_sha256: Some(bundle_sha),
                    approved: true,
                    notes: None,
                    reviewed_at_utc: None,
                }),
                require_human_review_for_level7: true,
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .expect("verify runs");

    assert_ne!(
        verify_rep.report.promotion.achieved_level,
        VerificationLevel::EngineeringChecked,
        "mock solver must NEVER reach Level 7"
    );
    assert!(
        matches!(
            verify_rep.report.promotion.gate_status,
            GateStatus::Blocked | GateStatus::Failed
        ),
        "expected Blocked or Failed, got {:?}",
        verify_rep.report.promotion.gate_status
    );
    let _ = slot.shutdown("sap5 offline test done").await;
}

#[tokio::test]
#[ignore = "Requires live CSI SAP2000 v26 installation + license on Windows"]
async fn sap5_live_windows_benchmark_b_suite_and_verify() {
    configure_test_signing_key();
    if locate_sap2000_worker_exe().is_none() {
        return;
    }

    let examples = [
        (
            "Example_1_001_live.sdb",
            r"D:\Verification\Analysis Examples\Example 1-001.sdb",
            "1",
        ),
        (
            "Example_2_001_thin_live.sdb",
            r"D:\Verification\Analysis Examples\Example 2-001-thin.sdb",
            "PLBEND",
        ),
    ];

    let slot = PersistentWorkerSlot::new();

    for (idx, (name, src_path, load_case)) in examples.iter().enumerate() {
        if !Path::new(src_path).exists() {
            panic!("Missing CSI verification example: {src_path}");
        }
        let ws = tempfile::tempdir().expect("tempdir");
        let proj = cemp_project::Project::new(
            format!("SAP5-LIVE-{idx}"),
            cemp_project::UnitSystemPreset::SiMKn,
        );
        proj.save_to_file(&ws.path().join("cemp_project.json"))
            .expect("save project");
        let manifest_path = ws.path().join("manifest.json");
        cemp_project::ArtifactManifest::new(proj.id.clone(), proj.revision)
            .save_atomically(&manifest_path)
            .expect("save manifest");

        let scratch_rel = (*name).to_string();
        std::fs::copy(src_path, ws.path().join(&scratch_rel)).expect("copy sdb");

        // 1. Live inspect
        let inspect = handle_sap2000_model_inspect_with_slot(
            ws.path(),
            &slot,
            &Sap2000ModelInspectParams {
                model_file: scratch_rel.clone(),
                unit_preset: Sap2000UnitPreset::KnMeterC,
                attach_to_running: false,
                process_id: None,
                include_model_data: true,
                allow_mock_host: false,
            },
        )
        .await
        .expect("live inspect");
        let ext_model: cemp_structural::ExtendedStructuralModel =
            serde_json::from_value(inspect["extended_model"].clone()).expect("ext_model");
        let model_json_rel = "models/extended_model.json";
        std::fs::create_dir_all(ws.path().join("models")).unwrap();
        std::fs::write(
            ws.path().join(model_json_rel),
            serde_json::to_vec_pretty(&ext_model).unwrap(),
        )
        .unwrap();
        let model_sha = ext_model.base.canonical_sha256().unwrap();

        // 2. Live preview & run
        let preview = handle_sap2000_analysis_preview_with_slot(
            ws.path(),
            &slot,
            &Sap2000AnalysisPreviewParams {
                model_file: scratch_rel.clone(),
                load_cases: Some(vec![(*load_case).to_string()]),
                allow_mock_host: false,
            },
        )
        .await
        .expect("live analysis preview");
        let token = preview["approval_token"]
            .as_str()
            .expect("approval token")
            .to_string();

        let run = handle_sap2000_analysis_run_with_slot(
            ws.path(),
            &slot,
            &Sap2000AnalysisRunParams {
                model_file: scratch_rel.clone(),
                load_cases: Some(vec![(*load_case).to_string()]),
                allow_unlock_before_run: true,
                approval_token: token,
                approved: true,
                timeout_ms: Some(300_000),
                allow_mock_host: false,
                simulate_timeout: false,
            },
        )
        .await
        .expect("live analysis run");
        assert_eq!(
            run["is_locked"], true,
            "expected locked after run, got: {run}"
        );
        println!(
            "SAP-5 RUN [{name}]: is_locked={}, sdb_sha256_after={}",
            run["is_locked"], run["sdb_sha256_after"]
        );
        let solved_sha = run["sdb_sha256_after"].as_str().unwrap().to_string();

        // 3. Live extract + DatabaseTables cross-check
        let bundle_rel = "results/live_bundle.json";
        let extract = handle_sap2000_results_extract_with_slot(
            ws.path(),
            &slot,
            &Sap2000ResultsExtractParams {
                model_file: scratch_rel.clone(),
                load_cases: Some(vec![(*load_case).to_string()]),
                load_combos: None,
                unit_preset: Sap2000UnitPreset::KnMeterC,
                include_mode_shapes: false,
                include_database_tables_cross_check: true,
                include_element_forces: true,
                expected_sdb_sha256: Some(solved_sha),
                output_bundle_path: Some(bundle_rel.to_string()),
                project_id: Some(proj.id.clone()),
                project_revision: Some(proj.revision),
                name_map: None,
                target_group: None,
                detail_level: cemp_structural::Sap2000ResultsDetailLevel::Full,
                raw_output_path: None,
                top_critical_count: 10,
                tower_definitions: Vec::new(),
                allow_mock_host: false,
            },
        )
        .await
        .expect("live extract");
        assert_eq!(extract["is_mock_data"], false);
        assert_eq!(
            extract["database_tables_cross_check"]["matches_within_tolerance"],
            true
        );
        let bundle_sha = extract["result_bundle_sha256"]
            .as_str()
            .unwrap()
            .to_string();

        // 4. Seal provenance
        let prov = handle_sap2000_analysis_provenance(
            ws.path(),
            &Sap2000AnalysisProvenanceParams {
                model_file: scratch_rel.clone(),
                analysis_id: format!("SAP5-LIVE-{idx}"),
                result_bundle_path: bundle_rel.to_string(),
                result_bundle_sha256: bundle_sha.clone(),
                solver_version: extract["program_version"].as_str().map(ToString::to_string),
                api_version: Some("2.006".to_string()),
                model_sha256: Some(model_sha.clone()),
                load_case_ids: vec![1],
                load_combination_ids: vec![],
                analysis_type: Some("linear_static".to_string()),
            },
        )
        .expect("seal provenance");
        assert_eq!(prov["status"], "PROVENANCE_SEALED");

        // 5. Verify with HumanEngineeringReview.approved = false -> MUST block Level 7
        let blocked = run_structural_verification_workflow(
            ws.path(),
            &StructuralVerifyParams {
                extended_model_file: Some(model_json_rel.to_string()),
                result_bundle_file: Some(bundle_rel.to_string()),
                project_file: Some("cemp_project.json".to_string()),
                manifest_file: Some("manifest.json".to_string()),
                context: VerificationEvidenceContext {
                    baseline_level: VerificationLevel::WorkflowVerified,
                    reaction_convention: SupportReactionConvention::ReactionOnStructure,
                    solver_evidence: Some(SolverExecutionEvidence {
                        solver_run_id: format!("SAP5-LIVE-{idx}"),
                        application: "CSI SAP2000".to_string(),
                        application_version: extract["program_version"]
                            .as_str()
                            .map(ToString::to_string),
                        lifecycle_state: SolverLifecycleState::Completed,
                        is_fake_solver: false,
                        has_results: true,
                        solved_model_sha256: model_sha.clone(),
                        result_bundle_sha256: Some(bundle_sha.clone()),
                        result_archive_path: Some(bundle_rel.to_string()),
                        manifest_integrity_valid: Some(true),
                        manifest_freshness_current: Some(true),
                        executed_at_utc: None,
                    }),
                    loading_spec: Some(LoadingVerificationSpec {
                        verified_load_case_ids: vec![1],
                        unverified_loading_notes: Vec::new(),
                        missing_expected_load_categories: Vec::new(),
                        require_load_combinations: false,
                    }),
                    human_review: Some(HumanEngineeringReview {
                        reviewer_name: "Lead Engineer".to_string(),
                        reviewer_credential: Some("PE".to_string()),
                        reviewed_model_sha256: model_sha.clone(),
                        reviewed_result_sha256: Some(bundle_sha.clone()),
                        approved: false,
                        notes: None,
                        reviewed_at_utc: None,
                    }),
                    require_human_review_for_level7: true,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .expect("verify unapproved");
        assert_ne!(
            blocked.report.promotion.achieved_level,
            VerificationLevel::EngineeringChecked
        );
        assert!(
            matches!(
                blocked.report.promotion.gate_status,
                GateStatus::Blocked | GateStatus::Failed
            ),
            "expected Blocked or Failed, got {:?}",
            blocked.report.promotion.gate_status
        );

        println!(
            "SAP-5 LIVE [{name}]: achieved_level_unapproved={:?}, base_reactions_si={}, db_crosscheck={}",
            blocked.report.promotion.achieved_level,
            extract["base_reactions_si"],
            extract["database_tables_cross_check"]
        );
    }

    let _ = slot.shutdown("sap5 live test done").await;
}
