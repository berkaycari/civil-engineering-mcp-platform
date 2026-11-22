use cemp_mcp::tools::{detect_system_info, SystemEnvironment};
use cemp_mcp::workers::runtime::PersistentWorkerSlot;
use cemp_mcp::workers::sap2000::locate_sap2000_worker_exe;
use cemp_mcp::workflows::sap2000::{
    handle_sap2000_analysis_preview_with_slot, handle_sap2000_health_with_slot,
    handle_sap2000_model_inspect_with_slot, handle_sap2000_results_extract_with_slot,
    Sap2000AnalysisPreviewParams, Sap2000HealthParams, Sap2000ModelInspectParams,
    Sap2000ResultsExtractParams,
};
use cemp_structural::Sap2000UnitPreset;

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
                allow_mock_host: false,
            },
        )
        .await
        .expect_err("missing .sdb must fail closed");
        assert!(
            err_missing.contains("SAP2000_MODEL_FILE_NOT_FOUND"),
            "unexpected err: {err_missing}"
        );

        let err_analysis = handle_sap2000_analysis_preview_with_slot(
            ws.path(),
            &live_slot,
            &Sap2000AnalysisPreviewParams {
                model_file: "tower.sdb".to_string(),
                load_cases: Some(vec!["DEAD".to_string()]),
                dry_run: true,
                allow_mock_host: false,
            },
        )
        .await
        .expect_err("live analysis must fail closed until SAP-3");
        assert!(
            err_analysis.contains("SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED"),
            "unexpected err: {err_analysis}"
        );
    }
    live_slot.shutdown("live test done").await;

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
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock inspect succeeds");
    assert_eq!(insp["is_mock_data"], true);
    assert_eq!(insp["sap2000_eunits_code"], 6);
    assert_eq!(insp["joint_count"], 12);

    let insp_cm = handle_sap2000_model_inspect_with_slot(
        ws.path(),
        &mock_slot,
        &Sap2000ModelInspectParams {
            model_file: "tower.sdb".to_string(),
            unit_preset: Sap2000UnitPreset::KnCmC,
            attach_to_running: false,
            process_id: None,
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
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock inspect succeeds for LbInF");
    assert_eq!(insp_lb["sap2000_eunits_code"], 1);

    let analysis = handle_sap2000_analysis_preview_with_slot(
        ws.path(),
        &mock_slot,
        &Sap2000AnalysisPreviewParams {
            model_file: "tower.sdb".to_string(),
            load_cases: Some(vec!["DEAD".to_string(), "MODAL".to_string()]),
            dry_run: true,
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock analysis preview succeeds");
    assert_eq!(analysis["is_mock_data"], true);
    assert_eq!(analysis["analysis_status"], "mock_preview_ready");

    let results = handle_sap2000_results_extract_with_slot(
        ws.path(),
        &mock_slot,
        &Sap2000ResultsExtractParams {
            model_file: "tower.sdb".to_string(),
            load_combos: Some(vec!["1.2DEAD+1.6LIVE".to_string()]),
            unit_preset: Sap2000UnitPreset::KnMeterC,
            allow_mock_host: true,
        },
    )
    .await
    .expect("mock results extract succeeds");
    assert_eq!(results["is_mock_data"], true);
    assert_eq!(results["unit_system"], "SI (kN, m, kNm)");
    assert!(!results["joint_displacements"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(!results["frame_forces"].as_array().unwrap().is_empty());

    mock_slot.shutdown("mock test done").await;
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

    slot.shutdown("sap1 live smoke done").await;
}
