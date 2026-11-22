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

        if cfg!(windows) {
            let sys = detect_system_info(&SystemEnvironment, ws.path());
            assert!(
                sys.sap2000_installed,
                "cemp_system_info must not report a false negative when SAP2000 COM ProgID is present: {:?}",
                sys.sap2000_details
            );
        }

        let err = handle_sap2000_model_inspect_with_slot(
            ws.path(),
            &live_slot,
            &Sap2000ModelInspectParams {
                model_file: "tower.sdb".to_string(),
                unit_preset: Sap2000UnitPreset::KnMeterC,
                allow_mock_host: false,
            },
        )
        .await
        .expect_err(
            "live model inspect must fail closed until SAP-1/SAP-2 live automation is implemented",
        );
        assert!(
            err.contains("SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED"),
            "unexpected err: {err}"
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
