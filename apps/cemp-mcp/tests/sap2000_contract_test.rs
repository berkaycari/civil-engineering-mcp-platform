use cemp_mcp::tools::{detect_system_info, SystemEnvironment};
use cemp_mcp::workers::runtime::PersistentWorkerSlot;
use cemp_mcp::workers::sap2000::locate_sap2000_worker_exe;
use cemp_mcp::workflows::sap2000::{
    handle_sap2000_analysis_preview_with_slot, handle_sap2000_analysis_provenance,
    handle_sap2000_analysis_reconcile_with_slot, handle_sap2000_analysis_run_with_slot,
    handle_sap2000_health_with_slot, handle_sap2000_model_inspect_with_slot,
    handle_sap2000_results_extract_with_slot, handle_sap2000_results_preview_with_slot,
    Sap2000AnalysisPreviewParams, Sap2000AnalysisProvenanceParams, Sap2000AnalysisReconcileParams,
    Sap2000AnalysisRunParams, Sap2000HealthParams, Sap2000ModelInspectParams,
    Sap2000ResultsExtractParams, Sap2000ResultsPreviewParams,
};
use cemp_structural::Sap2000UnitPreset;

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
async fn h6_04_sap2000_live_blocked_and_mock_contract_roundtrip() {
    if locate_sap2000_worker_exe().is_none() {
        // Non-Windows or unbuilt .NET worker environment: skip live IPC spawn cleanly.
        return;
    }

    let ws = tempfile::tempdir().expect("tempdir");

    // 1. Live mode (allow_mock_host = false): verify honest BLOCKED vs installed fail-closed status
    let live_slot = PersistentWorkerSlot::new();
    let health = handle_sap2000_health_with_slot(
        ws.path(),
        &live_slot,
        &Sap2000HealthParams {
            include_com_probe: true,
            allow_mock_host: false,
            ..Default::default()
        },
    )
    .await
    .expect("live health probe should return structured status");
    assert_eq!(health["is_mock_data"], false);
    if health["sap2000_installed"] == false {
        assert_eq!(health["status"], "BLOCKED");
        assert!(health["detail"]
            .as_str()
            .unwrap_or("")
            .contains("SAP2000 not installed"));

        let err = handle_sap2000_model_inspect_with_slot(
            ws.path(),
            &live_slot,
            &Sap2000ModelInspectParams {
                model_file: "tower.sdb".to_string(),
                unit_preset: Sap2000UnitPreset::KnMeterC,
                attach_to_running: false,
                process_id: None,
                include_model_data: false,
                allow_mock_host: false,
            },
        )
        .await
        .expect_err("live model inspect must fail closed when SAP2000 is not installed");
        assert!(
            err.contains("SAP2000_NOT_INSTALLED"),
            "unexpected err: {err}"
        );
    } else {
        assert_eq!(health["sap2000_installed"], true);
        assert_eq!(health["status"], "available");
        assert!(
            health["oapi_version"].as_f64().unwrap_or(0.0) >= 2.006,
            "expected OAPI >= 2.006, got: {health}"
        );

        if cfg!(windows) {
            let sys = detect_system_info(&SystemEnvironment, ws.path());
            assert!(
                sys.sap2000_installed,
                "cemp_system_info must not report a false negative when SAP2000 COM ProgID is present: {:?}",
                sys.sap2000_details
            );
        }

        let err_missing = handle_sap2000_model_inspect_with_slot(
            ws.path(),
            &live_slot,
            &Sap2000ModelInspectParams {
                model_file: "nonexistent_tower.sdb".to_string(),
                unit_preset: Sap2000UnitPreset::KnMeterC,
                attach_to_running: false,
                process_id: None,
                include_model_data: false,
                allow_mock_host: false,
            },
        )
        .await
        .expect_err("missing .sdb must fail closed");
        assert!(
            err_missing.contains("SAP2000_MODEL_FILE_NOT_FOUND"),
            "unexpected err: {err_missing}"
        );

        let err_results = handle_sap2000_results_extract_with_slot(
            ws.path(),
            &live_slot,
            &Sap2000ResultsExtractParams {
                model_file: "nonexistent_tower.sdb".to_string(),
                load_cases: None,
                load_combos: None,
                unit_preset: Sap2000UnitPreset::KnMeterC,
                include_mode_shapes: false,
                include_database_tables_cross_check: true,
                include_element_forces: true,
                expected_sdb_sha256: None,
                output_bundle_path: None,
                project_id: None,
                project_revision: None,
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
        .expect_err("live results extract on missing file must fail closed");
        assert!(
            err_results.contains("SAP2000_MODEL_FILE_NOT_FOUND"),
            "unexpected err: {err_results}"
        );
    }
    let _ = live_slot.shutdown("live test done").await;

    // 2. Explicit offline mock contract mode (allow_mock_host = true): all 4 capabilities succeed with is_mock_data=true
    let mock_slot = PersistentWorkerSlot::new();
    let mock_health = handle_sap2000_health_with_slot(
        ws.path(),
        &mock_slot,
        &Sap2000HealthParams {
            include_com_probe: false,
            allow_mock_host: true,
            ..Default::default()
        },
    )
    .await
    .expect("mock health succeeds");
    assert_eq!(mock_health["is_mock_data"], true);
    assert_eq!(mock_health["verification_level"], "ContractVerified");

    let insp = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &mock_slot,
        &Sap2000ModelInspectParams {
            model_file: "tower.sdb".to_string(),
            unit_preset: Sap2000UnitPreset::KnMeterC,
            attach_to_running: false,
            process_id: None,
            include_model_data: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock inspect succeeds");
    assert_eq!(insp["is_mock_data"], true);
    assert_eq!(insp["sap2000_eunits_code"], 6);
    assert_eq!(insp["joint_count"], 2);

    let insp_full = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &mock_slot,
        &Sap2000ModelInspectParams {
            model_file: "tower.sdb".to_string(),
            unit_preset: Sap2000UnitPreset::KnMeterC,
            attach_to_running: false,
            process_id: None,
            include_model_data: true,
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock full inspect succeeds");
    let mock_ext: cemp_structural::ExtendedStructuralModel =
        serde_json::from_value(insp_full["extended_model"].clone())
            .expect("deserialize mock extended_model");
    mock_ext.validate().expect("mock extended_model validates");
    assert_eq!(mock_ext.base.nodes.len(), 2);
    assert_eq!(mock_ext.base.members.len(), 1);

    let insp_cm = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &mock_slot,
        &Sap2000ModelInspectParams {
            model_file: "tower.sdb".to_string(),
            unit_preset: Sap2000UnitPreset::KnCmC,
            attach_to_running: false,
            process_id: None,
            include_model_data: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock inspect succeeds for KnCmC");
    assert_eq!(insp_cm["sap2000_eunits_code"], 13);

    let insp_lb = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &mock_slot,
        &Sap2000ModelInspectParams {
            model_file: "tower.sdb".to_string(),
            unit_preset: Sap2000UnitPreset::LbInF,
            attach_to_running: false,
            process_id: None,
            include_model_data: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock inspect succeeds for LbInF");
    assert_eq!(insp_lb["sap2000_eunits_code"], 1);

    configure_test_signing_key();
    let analysis = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &mock_slot,
        &Sap2000AnalysisPreviewParams {
            model_file: "tower.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string(), "MODAL".to_string()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock analysis preview succeeds");
    assert_eq!(analysis["is_mock_data"], true);
    assert_eq!(analysis["analysis_status"], "mock_preview_ready");
    assert!(analysis["approval_token"].as_str().is_some());

    let results = handle_sap2000_results_extract_with_slot(
        ws.path(),
        &mock_slot,
        &Sap2000ResultsExtractParams {
            model_file: "tower.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            load_combos: Some(vec!["1.2DEAD+1.6LIVE".to_string()]),
            unit_preset: Sap2000UnitPreset::KnMeterC,
            include_mode_shapes: false,
            include_database_tables_cross_check: false,
            include_element_forces: true,
            expected_sdb_sha256: None,
            output_bundle_path: None,
            project_id: Some("PROJ-MOCK".to_string()),
            project_revision: Some(1),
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
    .expect("mock results extract succeeds");
    assert_eq!(results["is_mock_data"], true);
    assert_eq!(results["unit_system"], "SI (kN, m, kNm)");
    assert!(results["result_bundle_sha256"].as_str().is_some());
    assert!(results["dynamic_result_bundle_sha256"].as_str().is_some());
    assert!(!results["joint_displacements"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(!results["frame_forces"].as_array().unwrap().is_empty());

    let _ = mock_slot.shutdown("mock test done").await;
}

#[tokio::test]
#[ignore = "live SAP2000 OAPI runtime smoke test; launches isolated headless SAP2000 on scratch copy of Example 1-001.sdb"]
async fn sap1_live_oapi_health_and_isolated_sdb_metadata_smoke() {
    if !cfg!(windows) || locate_sap2000_worker_exe().is_none() {
        return;
    }

    let sample_sdb = std::path::Path::new(r"D:\Verification\Analysis Examples\Example 1-001.sdb");
    if !sample_sdb.is_file() {
        return;
    }

    let ws = tempfile::tempdir().expect("tempdir");
    let scratch_name = "Example_1_001.sdb";
    std::fs::copy(sample_sdb, ws.path().join(scratch_name)).expect("copy sample sdb");

    let slot = PersistentWorkerSlot::new();
    let health = handle_sap2000_health_with_slot(
        ws.path(),
        &slot,
        &Sap2000HealthParams {
            include_com_probe: true,
            attach_to_running: true,
            process_id: None,
            verify_oapi_version: true,
            allow_mock_host: false,
        },
    )
    .await
    .expect("live SAP2000 health probe");
    println!(
        "SAP-1 LIVE HEALTH: {}",
        serde_json::to_string_pretty(&health).unwrap()
    );
    assert_eq!(health["is_mock_data"], false);
    assert_eq!(health["sap2000_installed"], true);
    assert_eq!(health["compatibility_status"], "VERIFIED");
    assert!(health["oapi_version"].as_f64().unwrap_or(0.0) >= 2.006);

    let inspect = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelInspectParams {
            model_file: scratch_name.to_string(),
            unit_preset: Sap2000UnitPreset::KnMeterC,
            attach_to_running: false,
            process_id: None,
            include_model_data: false,
            allow_mock_host: false,
        },
    )
    .await
    .expect("live isolated SAP2000 model inspect");
    println!(
        "SAP-1 LIVE INSPECT: {}",
        serde_json::to_string_pretty(&inspect).unwrap()
    );
    assert_eq!(inspect["is_mock_data"], false);
    assert_eq!(inspect["session_ownership"], "CempLaunchedOwned");
    assert_eq!(inspect["program_level"], "Ultimate");
    assert_eq!(inspect["database_eunits_code"], 3);
    assert_eq!(inspect["sap2000_eunits_code"], 6);
    assert!(inspect["oapi_version"].as_f64().unwrap_or(0.0) >= 2.006);
    assert!(inspect["joint_count"].as_i64().unwrap_or(0) > 0);

    let _ = slot.shutdown("sap1 live smoke done").await;
}

#[tokio::test]
#[ignore = "live SAP2000 SAP-2 test; inspects copied CSI Example 1-001.sdb (frame) and Example 2-001-thin.sdb (shell) into validated ExtendedStructuralModel"]
async fn sap2_live_model_inspect_maps_frame_and_shell_sdb_to_validated_extended_model() {
    if !cfg!(windows) || locate_sap2000_worker_exe().is_none() {
        return;
    }

    let frame_src = std::path::Path::new(r"D:\Verification\Analysis Examples\Example 1-001.sdb");
    let shell_src =
        std::path::Path::new(r"D:\Verification\Analysis Examples\Example 2-001-thin.sdb");
    if !frame_src.is_file() || !shell_src.is_file() {
        return;
    }

    let ws = tempfile::tempdir().expect("tempdir");
    std::fs::copy(frame_src, ws.path().join("Example_1_001.sdb")).expect("copy frame sdb");
    std::fs::copy(shell_src, ws.path().join("Example_2_001_thin.sdb")).expect("copy shell sdb");

    let slot = PersistentWorkerSlot::new();

    for (file_name, expect_frames, expect_areas) in [
        ("Example_1_001.sdb", true, false),
        ("Example_2_001_thin.sdb", false, true),
    ] {
        let resp = handle_sap2000_model_inspect_with_slot(
            ws.path(),
            &slot,
            &Sap2000ModelInspectParams {
                model_file: file_name.to_string(),
                unit_preset: Sap2000UnitPreset::KnMeterC,
                attach_to_running: false,
                process_id: None,
                include_model_data: true,
                allow_mock_host: false,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("live SAP-2 inspect failed for {file_name}: {e}"));

        assert_eq!(resp["is_mock_data"], false);
        assert_eq!(resp["session_ownership"], "CempLaunchedOwned");
        assert_eq!(resp["verification_level"], "ApiSuccess");
        assert!(resp["sdb_sha256_before"].is_string());
        assert_eq!(resp["sdb_sha256_before"], resp["sdb_sha256_after"]);
        assert_eq!(
            resp["database_tables_cross_check"]["matches_oapi_joint_count"],
            true
        );

        let ext: cemp_structural::ExtendedStructuralModel =
            serde_json::from_value(resp["extended_model"].clone())
                .unwrap_or_else(|e| panic!("deserialize extended_model for {file_name}: {e}"));
        ext.validate().unwrap_or_else(|e| {
            panic!("ExtendedStructuralModel::validate failed for {file_name}: {e}")
        });
        assert!(!ext.base.nodes.is_empty(), "{file_name} must have nodes");
        println!(
            "SAP-2 LIVE {}: counts=(joints={}, frames={}, areas={}, mats={}, fsecs={}, asecs={}), unsupported={}",
            file_name,
            resp["model_snapshot"]["joints"].as_array().map(|a| a.len()).unwrap_or(0),
            resp["model_snapshot"]["frames"].as_array().map(|a| a.len()).unwrap_or(0),
            resp["model_snapshot"]["areas"].as_array().map(|a| a.len()).unwrap_or(0),
            resp["model_snapshot"]["materials"].as_array().map(|a| a.len()).unwrap_or(0),
            resp["model_snapshot"]["frame_sections"].as_array().map(|a| a.len()).unwrap_or(0),
            resp["model_snapshot"]["area_sections"].as_array().map(|a| a.len()).unwrap_or(0),
            serde_json::to_string(&resp["unsupported_entities"]).unwrap(),
        );
        if expect_frames {
            assert!(
                !ext.base.members.is_empty(),
                "{file_name} must have members"
            );
            assert!(
                !ext.base.cross_sections.is_empty(),
                "{file_name} must have cross_sections"
            );
        }
        if expect_areas {
            assert!(!ext.surfaces.is_empty(), "{file_name} must have surfaces");
            assert!(
                !ext.surface_thicknesses.is_empty(),
                "{file_name} must have surface_thicknesses"
            );
        }
        println!(
            "SAP-2 LIVE {}: summary={}",
            file_name,
            serde_json::to_string(&resp["extended_model_summary"]).unwrap()
        );
    }

    let _ = slot.shutdown("sap2 live test done").await;
}

#[tokio::test]
async fn sap3_hmac_token_replay_tamper_and_reconciliation_ledger_test() {
    if locate_sap2000_worker_exe().is_none() {
        return;
    }
    configure_test_signing_key();

    let ws = tempfile::tempdir().expect("tempdir");
    let slot = PersistentWorkerSlot::new();

    let preview = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisPreviewParams {
            model_file: "tower_sap3.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("preview succeeds");
    let token = preview["approval_token"].as_str().unwrap().to_string();

    // 1. Must reject approved=false
    let err_unapproved = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: "tower_sap3.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            allow_unlock_before_run: false,
            approved: false,
            approval_token: token.clone(),
            timeout_ms: None,
            allow_mock_host: true,
            simulate_timeout: false,
        },
    )
    .await
    .expect_err("unapproved run must fail");
    assert!(err_unapproved.contains("approval_required"));

    // 2. Must reject tampered load_cases
    let err_tamper = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: "tower_sap3.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string(), "EQX".to_string()]),
            allow_unlock_before_run: false,
            approved: true,
            approval_token: token.clone(),
            timeout_ms: None,
            allow_mock_host: true,
            simulate_timeout: false,
        },
    )
    .await
    .expect_err("tampered load_cases must fail token verification");
    assert!(!err_tamper.is_empty());

    // 3. Simulated timeout consumes nonce and locks ledger in RECONCILIATION_REQUIRED
    let err_timeout = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: "tower_sap3.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            allow_unlock_before_run: false,
            approved: true,
            approval_token: token.clone(),
            timeout_ms: None,
            allow_mock_host: true,
            simulate_timeout: true,
        },
    )
    .await
    .expect_err("simulated timeout must fail with RECONCILIATION_REQUIRED");
    assert!(err_timeout.contains("RECONCILIATION_REQUIRED"));

    // 4. Replay of same token must fail
    let err_replay = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: "tower_sap3.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            allow_unlock_before_run: false,
            approved: true,
            approval_token: token,
            timeout_ms: None,
            allow_mock_host: true,
            simulate_timeout: false,
        },
    )
    .await
    .expect_err("replayed token must be rejected");
    assert!(!err_replay.is_empty());

    // 5. Fresh token must STILL be blocked by RECONCILIATION_REQUIRED before reconcile
    let preview2 = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisPreviewParams {
            model_file: "tower_sap3.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("preview2 succeeds");
    let token2 = preview2["approval_token"].as_str().unwrap().to_string();

    let err_blocked = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: "tower_sap3.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            allow_unlock_before_run: false,
            approved: true,
            approval_token: token2.clone(),
            timeout_ms: None,
            allow_mock_host: true,
            simulate_timeout: false,
        },
    )
    .await
    .expect_err("retry before reconcile must be blocked");
    assert!(err_blocked.contains("RECONCILIATION_REQUIRED"));

    // 6. Reconcile clears the unresolved ledger entry
    let rec = handle_sap2000_analysis_reconcile_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisReconcileParams {
            model_file: "tower_sap3.sdb".to_string(),
            target_cases: Some(vec!["DEAD".to_string()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("reconcile succeeds");
    assert_eq!(rec["ledger_reconciled"], true);
    assert_eq!(rec["all_target_cases_finished"], true);

    // 7. Fresh preview + run now succeeds
    let preview3 = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisPreviewParams {
            model_file: "tower_sap3.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            allow_mock_host: true,
        },
    )
    .await
    .expect("preview3 succeeds");
    let token3 = preview3["approval_token"].as_str().unwrap().to_string();

    let run_ok = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: "tower_sap3.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            allow_unlock_before_run: false,
            approved: true,
            approval_token: token3,
            timeout_ms: None,
            allow_mock_host: true,
            simulate_timeout: false,
        },
    )
    .await
    .expect("run succeeds after reconcile");
    assert_eq!(run_ok["analysis_status"], "mock_completed");
    assert_eq!(run_ok["is_locked"], true);
    assert_eq!(
        run_ok["solver_execution_evidence"]["lifecycle_state"],
        "completed"
    );

    let _ = slot.shutdown("sap3 offline test done").await;
}

#[tokio::test]
#[ignore = "live SAP2000 SAP-3 test; runs live RunAnalysis on isolated scratch copy of Example 1-001.sdb and reconciles"]
async fn sap3_live_scratch_solve_and_reconcile() {
    if !cfg!(windows) || locate_sap2000_worker_exe().is_none() {
        return;
    }
    let sample = std::path::Path::new(r"D:\Verification\Analysis Examples\Example 1-001.sdb");
    if !sample.is_file() {
        return;
    }

    configure_test_signing_key();

    let ws = tempfile::tempdir().expect("tempdir");
    let scratch_name = "Example_1_001_solve.sdb";
    std::fs::copy(sample, ws.path().join(scratch_name)).expect("copy sample sdb");

    let slot = PersistentWorkerSlot::new();

    let preview = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisPreviewParams {
            model_file: scratch_name.to_string(),
            load_cases: Some(vec!["1".to_string()]),
            allow_mock_host: false,
        },
    )
    .await
    .expect("live preview succeeds");
    assert_eq!(preview["is_mock_data"], false);
    assert_eq!(preview["analysis_status"], "preview_ready");
    assert_eq!(preview["sdb_sha256_before"], preview["sdb_sha256_after"]);
    let token = preview["approval_token"].as_str().unwrap().to_string();

    let run = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: scratch_name.to_string(),
            load_cases: Some(vec!["1".to_string()]),
            allow_unlock_before_run: true,
            approved: true,
            approval_token: token,
            timeout_ms: Some(300_000),
            allow_mock_host: false,
            simulate_timeout: false,
        },
    )
    .await
    .expect("live SAP2000 RunAnalysis succeeds");
    assert_eq!(run["is_mock_data"], false);
    assert_eq!(run["analysis_status"], "completed");
    assert_eq!(run["is_locked"], true);
    assert_eq!(run["solver_execution_evidence"]["is_fake_solver"], false);
    assert_eq!(run["solver_execution_evidence"]["has_results"], true);
    println!(
        "SAP-3 LIVE RUN: {}",
        serde_json::to_string_pretty(&run).unwrap()
    );

    let reconcile = handle_sap2000_analysis_reconcile_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisReconcileParams {
            model_file: scratch_name.to_string(),
            target_cases: Some(vec!["1".to_string()]),
            allow_mock_host: false,
        },
    )
    .await
    .expect("live reconcile succeeds");
    assert_eq!(reconcile["is_mock_data"], false);
    assert_eq!(reconcile["is_locked"], true);
    assert_eq!(reconcile["all_target_cases_finished"], true);
    assert_eq!(reconcile["reconciled_outcome"], "COMPLETED_VERIFIED");

    let _ = slot.shutdown("sap3 live test done").await;
}

#[tokio::test]
#[ignore = "live SAP2000 SAP-4 test; solves scratch Example 1-001.sdb, extracts SI StructuralResultBundle, verifies DatabaseTables cross-check, rejects stale SHA, and seals AnalysisProvenanceRecord v2 in manifest.json"]
async fn sap4_live_results_extract_si_crosscheck_and_provenance_seal() {
    if !cfg!(windows) || locate_sap2000_worker_exe().is_none() {
        return;
    }
    let sample = std::path::Path::new(r"D:\Verification\Analysis Examples\Example 1-001.sdb");
    if !sample.is_file() {
        return;
    }

    configure_test_signing_key();
    let ws = tempfile::tempdir().expect("tempdir");
    let manifest_path = ws.path().join("manifest.json");
    let manifest = cemp_project::ArtifactManifest::new("PROJ-SAP4", 1);
    manifest
        .save_atomically(&manifest_path)
        .expect("save manifest");

    let scratch_name = "Example_1_001_sap4.sdb";
    std::fs::copy(sample, ws.path().join(scratch_name)).expect("copy sample sdb");

    let slot = PersistentWorkerSlot::new();

    // 1. Solve via SAP-3
    let preview = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisPreviewParams {
            model_file: scratch_name.to_string(),
            load_cases: Some(vec!["1".to_string()]),
            allow_mock_host: false,
        },
    )
    .await
    .expect("preview");
    let token = preview["approval_token"].as_str().unwrap().to_string();

    let run = handle_sap2000_analysis_run_with_slot(
        ws.path(),
        &slot,
        &Sap2000AnalysisRunParams {
            model_file: scratch_name.to_string(),
            load_cases: Some(vec!["1".to_string()]),
            allow_unlock_before_run: true,
            approved: true,
            approval_token: token,
            timeout_ms: Some(300_000),
            allow_mock_host: false,
            simulate_timeout: false,
        },
    )
    .await
    .expect("live solve");
    let solved_sha = run["sdb_sha256_after"].as_str().unwrap().to_string();

    // 2. Results preview
    let res_preview = handle_sap2000_results_preview_with_slot(
        ws.path(),
        &slot,
        &Sap2000ResultsPreviewParams {
            model_file: scratch_name.to_string(),
            load_cases: Some(vec!["1".to_string()]),
            load_combos: None,
            unit_preset: Sap2000UnitPreset::KnMeterC,
            expected_sdb_sha256: Some(solved_sha.clone()),
            allow_mock_host: false,
        },
    )
    .await
    .expect("results preview");
    assert_eq!(res_preview["preview_only"], true);
    assert_eq!(res_preview["is_locked"], true);

    // 3. Stale SDB SHA-256 rejection
    let err_stale = handle_sap2000_results_extract_with_slot(
        ws.path(),
        &slot,
        &Sap2000ResultsExtractParams {
            model_file: scratch_name.to_string(),
            load_cases: Some(vec!["1".to_string()]),
            load_combos: None,
            unit_preset: Sap2000UnitPreset::KnMeterC,
            include_mode_shapes: false,
            include_database_tables_cross_check: true,
            include_element_forces: true,
            expected_sdb_sha256: Some("0".repeat(64)),
            output_bundle_path: None,
            project_id: Some("PROJ-SAP4".to_string()),
            project_revision: Some(1),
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
    .expect_err("stale sha must fail closed");
    assert!(
        err_stale.contains("SAP2000_STALE_RESULT"),
        "err={err_stale}"
    );

    // 4. Live results extract with DatabaseTables cross-check & SI bundle persistence
    let bundle_rel = "results/sap2000_static_bundle.json";
    let extract = handle_sap2000_results_extract_with_slot(
        ws.path(),
        &slot,
        &Sap2000ResultsExtractParams {
            model_file: scratch_name.to_string(),
            load_cases: Some(vec!["1".to_string()]),
            load_combos: None,
            unit_preset: Sap2000UnitPreset::KnMeterC,
            include_mode_shapes: false,
            include_database_tables_cross_check: true,
            include_element_forces: true,
            expected_sdb_sha256: Some(solved_sha.clone()),
            output_bundle_path: Some(bundle_rel.to_string()),
            project_id: Some("PROJ-SAP4".to_string()),
            project_revision: Some(1),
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
    .expect("live results extract");
    assert_eq!(extract["is_mock_data"], false);
    assert_eq!(extract["is_locked"], true);
    assert_eq!(
        extract["database_tables_cross_check"]["matches_within_tolerance"],
        true
    );
    let bundle: cemp_structural::StructuralResultBundle =
        serde_json::from_value(extract["result_bundle"].clone())
            .expect("deserialize result_bundle");
    bundle.validate().expect("live result_bundle validates");
    assert!(!bundle.result_set.nodal_displacements.is_empty());
    assert!(!bundle.result_set.support_reactions.is_empty());
    assert!(!bundle.result_set.member_internal_forces.is_empty());
    let bundle_sha = extract["result_bundle_sha256"]
        .as_str()
        .unwrap()
        .to_string();

    // 5. Seal AnalysisProvenanceRecord v2 & verify manifest.json
    let prov = handle_sap2000_analysis_provenance(
        ws.path(),
        &Sap2000AnalysisProvenanceParams {
            model_file: scratch_name.to_string(),
            analysis_id: "SAP4-LIVE-CASE1".to_string(),
            result_bundle_path: bundle_rel.to_string(),
            result_bundle_sha256: bundle_sha,
            solver_version: extract["program_version"].as_str().map(ToString::to_string),
            api_version: Some("2.006".to_string()),
            model_sha256: Some(solved_sha),
            load_case_ids: vec![1],
            load_combination_ids: vec![],
            analysis_type: Some("linear_static".to_string()),
        },
    )
    .expect("seal provenance");
    assert_eq!(prov["status"], "PROVENANCE_SEALED");
    assert_eq!(prov["schema_version"], "cemp.analysis.provenance.v2");

    let reloaded =
        cemp_project::ArtifactManifest::load_from_file(&manifest_path).expect("reload manifest");
    let report = reloaded.verify_on_disk(ws.path());
    assert!(
        report.is_all_valid,
        "manifest verify_on_disk failed: {report:?}"
    );
    let rec_ver = reloaded.verify_analysis_record("SAP4-LIVE-CASE1", None, None);
    assert!(
        rec_ver.record_sha256_valid,
        "verify_analysis_record failed: {rec_ver:?}"
    );
    println!(
        "SAP-4 LIVE EXTRACT & PROVENANCE: bundle_summary={}, cross_check={}, record_sha256={}",
        serde_json::to_string(&bundle.summary).unwrap(),
        serde_json::to_string(&extract["database_tables_cross_check"]).unwrap(),
        prov["record_sha256"]
    );

    let _ = slot.shutdown("sap4 live test done").await;
}

#[tokio::test]
async fn sap2000_5_issues_regression_mock_e2e() {
    if locate_sap2000_worker_exe().is_none() {
        return;
    }
    configure_test_signing_key();
    let ws = tempfile::tempdir().expect("tempdir");
    let slot = PersistentWorkerSlot::new();

    // Issue 1 & 5: inspect summary/full count parity, unmatched_unused_defaults, \\?\ normalization
    let verbatim_sdb = format!(r"\\?\{}", ws.path().join("r07_twin.sdb").to_string_lossy());
    let summary = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelInspectParams {
            model_file: verbatim_sdb.clone(),
            unit_preset: Sap2000UnitPreset::KnMeterC,
            attach_to_running: false,
            process_id: None,
            include_model_data: false,
            allow_mock_host: true,
        },
    )
    .await
    .expect("summary inspect");
    let full = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &slot,
        &Sap2000ModelInspectParams {
            model_file: verbatim_sdb,
            unit_preset: Sap2000UnitPreset::KnMeterC,
            attach_to_running: false,
            process_id: None,
            include_model_data: true,
            allow_mock_host: true,
        },
    )
    .await
    .expect("full inspect");
    assert!(!summary["model_file"].as_str().unwrap().starts_with(r"\\?\"));
    assert_eq!(summary["joint_count"], full["joint_count"]);
    assert_eq!(summary["frame_count"], full["frame_count"]);
    assert_eq!(summary["area_count"], full["area_count"]);
    assert_eq!(summary["link_count"], full["link_count"]);
    assert_eq!(summary["restraint_count"], full["restraint_count"]);
    let unused_defaults = full["unmatched_unused_defaults"]
        .as_array()
        .expect("unmatched_unused_defaults array");
    assert!(
        unused_defaults.iter().any(|u| u["name"] == "4000Psi"),
        "Expected unreferenced 4000Psi separated into unmatched_unused_defaults: {unused_defaults:?}"
    );

    // Issue 2 & 5: compact summary extraction + direct disk raw offload
    let log_path = ws.path().join("r07_twin.LOG");
    std::fs::write(
        &log_path,
        " NUMBER OF EQUILIBRIUM EQUATIONS        =       12000\n\
         NUMBER OF NEGATIVE STIFFNESS EIGENVALUES =           0\n",
    )
    .unwrap();
    let results = handle_sap2000_results_extract_with_slot(
        ws.path(),
        &slot,
        &Sap2000ResultsExtractParams {
            model_file: ws.path().join("r07_twin.sdb").to_string_lossy().to_string(),
            load_cases: Some(vec!["DEAD".to_string()]),
            load_combos: None,
            unit_preset: Sap2000UnitPreset::KnMeterC,
            include_mode_shapes: false,
            include_database_tables_cross_check: false,
            include_element_forces: true,
            expected_sdb_sha256: None,
            output_bundle_path: None,
            project_id: None,
            project_revision: None,
            name_map: None,
            target_group: None,
            detail_level: cemp_structural::Sap2000ResultsDetailLevel::Summary,
            raw_output_path: Some("results/r07_raw.json".to_string()),
            top_critical_count: 5,
            tower_definitions: Vec::new(),
            allow_mock_host: true,
        },
    )
    .await
    .expect("compact summary extract with raw disk offload");
    assert_eq!(results["detail_level"], "summary");
    assert!(results["joint_displ_rows"].is_null());
    assert!(results["result_bundle"].is_null());
    assert!(results["raw_output_file"]["sha256"].as_str().unwrap().len() == 64);
    assert!(ws.path().join("results/r07_raw.json").is_file());
    assert_eq!(
        results["analysis_summary"]["schema_version"],
        "cemp.sap2000.analysis_summary.v1"
    );

    // Issue 3: unstable orthotropic material rejected before model_apply
    let mut bad_mat_ext: cemp_structural::ExtendedStructuralModel =
        serde_json::from_value(full["extended_model"].clone()).expect("ext model");
    bad_mat_ext
        .orthotropic_materials
        .push(cemp_structural::StructuralOrthotropicMaterial {
            id: 99,
            name: "UNSTABLE_BALSA".to_string(),
            category: cemp_structural::MaterialCategory::Other,
            e1: cemp_units::StressPa::new(3.2e9),
            e2: cemp_units::StressPa::new(3.0e9),
            e3: Some(cemp_units::StressPa::new(3.0e9)),
            g12: cemp_units::StressPa::new(1.8e8),
            g13: Some(cemp_units::StressPa::new(1.6e8)),
            g23: Some(cemp_units::StressPa::new(1.5e8)),
            nu12: cemp_units::FiniteFactor::try_new(0.55).unwrap(),
            nu13: Some(cemp_units::FiniteFactor::try_new(0.55).unwrap()),
            nu23: Some(cemp_units::FiniteFactor::try_new(0.55).unwrap()),
            unit_weight: cemp_units::SpecificWeightNM3::new(1471.0),
            density: Some(cemp_units::DensityKgM3::new(150.0)),
            fiber_axis_convention: Default::default(),
            parallel_strength: None,
            perpendicular_strength: None,
            shear_strength: None,
            provenance: Some(cemp_structural::InputProvenanceStatus::Assumed),
            property_provenance: None,
            comment: None,
        });
    let bad_mat_model = serde_json::to_value(&bad_mat_ext).expect("serialize bad ortho");
    let blocked_preview = cemp_mcp::workflows::sap2000::handle_sap2000_model_preview_with_slot(
        ws.path(),
        &slot,
        &cemp_mcp::workflows::sap2000::Sap2000ModelPreviewParams {
            model_file: "bad_ortho.sdb".to_string(),
            extended_model_path: None,
            extended_model_json: Some(bad_mat_model),
            groups: None,
            overwrite: true,
            allow_mock_host: true,
        },
    )
    .await
    .expect_err("unstable orthotropic matrix must block before model_apply");
    assert!(
        blocked_preview.contains("negative discriminant")
            || blocked_preview.contains("orthotropic_material_not_positive_definite")
            || blocked_preview.contains("positive definite"),
        "unexpected err: {blocked_preview}"
    );

    let _ = slot.shutdown("regression e2e done").await;
}
