//! Integration tests for RFEM 6 Python worker (M6.1).

use cemp_mcp::workers::rfem::{
    build_rfem_worker_spec, compute_canonical_analysis_plan_hash,
    compute_canonical_results_plan_hash, hmac_sha256, locate_rfem_python_exe,
    locate_rfem_worker_script, rfem_capabilities, set_test_approval_signing_key,
    validate_rfem_endpoint, ApprovalLedger, RfemAnalysisPreviewParams, RfemAnalysisReconcileParams,
    RfemAnalysisRunParams, RfemDynamicResultsExtractParams, RfemExportApplyParams,
    RfemExportPreviewParams, RfemModelApplyParams, RfemModelApprovalToken, RfemModelPreviewParams,
    RfemResultsExtractParams, RfemResultsPreviewParams, CAP_RFEM_ANALYSIS_RECONCILE,
    CAP_RFEM_ANALYSIS_RUN, CAP_RFEM_APPLICATION_INFO, CAP_RFEM_DYNAMIC_RESULTS_EXTRACT,
    CAP_RFEM_HEALTH, CAP_RFEM_MODEL_EXPORT, CAP_RFEM_MODEL_INSPECT, CAP_RFEM_MODEL_MUTATE,
    CAP_RFEM_RESULTS_EXTRACT, CAP_RFEM_RESULTS_PREVIEW, DEFAULT_RFEM_6_16_PYTHON_EXE,
    RFEM_WORKER_ID,
};
use cemp_mcp::workflows::rfem::{
    apply_rfem_export_workflow, apply_rfem_model_workflow, build_analysis_confirmation_phrase,
    build_confirmation_phrase, build_harness_analysis_preview_details,
    build_harness_preview_details, build_harness_results_preview_details,
    build_results_confirmation_phrase, classify_analysis_outcome, classify_apply_outcome,
    create_benchmark_portal_frame, extract_rfem_dynamic_results_workflow,
    extract_rfem_results_workflow, get_rfem_application_info_workflow, get_rfem_health_workflow,
    inspect_rfem_model_workflow, observe_rfem_results_preview_workflow,
    persist_and_verify_result_bundle, preview_rfem_analysis_workflow, preview_rfem_export_workflow,
    preview_rfem_model_workflow, preview_rfem_results_workflow, reconcile_rfem_analysis_workflow,
    run_rfem_analysis_workflow, validate_harness_plan_hash, verify_analysis_confirmation_phrase,
    verify_confirmation_phrase, verify_persisted_result_bundle_on_disk,
    verify_results_confirmation_phrase, RfemApplicationInfoParams, RfemHealthParams,
    RfemInspectModelParams, RfemModelApplyReport, RfemVerificationReport, RfemWorkflowError,
};
use cemp_structural::*;
use cemp_units::{
    Angle, Area, Density, EngineeringUnit, FiniteFactor, Force, ForcePerLength, Length, Moment,
    PoissonRatio, SecondMomentOfArea, SpecificWeight, Stress, ThermalExpansion,
};
use std::path::PathBuf;
use tempfile::tempdir;

static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn mock_test_python_exe() -> Option<PathBuf> {
    static CACHED: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    CACHED
        .get_or_init(|| {
            std::thread::spawn(|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .ok()?;
                let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
                let worker_root = manifest_dir
                    .parent()
                    .and_then(|p| p.parent())
                    .map(|r| r.join("workers").join("python-runtime"))
                    .unwrap_or_else(|| PathBuf::from("workers/python-runtime"));
                let cfg = cemp_python_runtime::PythonRuntimeConfig::for_worker_root(worker_root);
                let info = rt.block_on(cemp_python_runtime::InterpreterDiscovery::discover(&cfg));
                info.selected_interpreter.map(|i| i.executable)
            })
            .join()
            .ok()
            .flatten()
        })
        .clone()
}

struct TestKeyGuard {
    injected_python_env: bool,
}
impl TestKeyGuard {
    fn new() -> Self {
        let mut injected_python_env = false;
        if std::env::var_os("CEMP_RFEM_PYTHON_EXE").is_none() && locate_rfem_python_exe().is_none()
        {
            if let Some(py) = mock_test_python_exe() {
                std::env::set_var("CEMP_RFEM_PYTHON_EXE", py);
                injected_python_env = true;
            }
        }
        #[cfg(debug_assertions)]
        {
            let _ = set_test_approval_signing_key(Some(vec![0x42u8; 32]));
        }
        #[cfg(not(debug_assertions))]
        {
            std::env::set_var(
                "CEMP_RFEM_APPROVAL_KEY",
                "cemp_test_approval_secret_key_32_bytes_long!",
            );
        }
        TestKeyGuard {
            injected_python_env,
        }
    }
}
impl Drop for TestKeyGuard {
    fn drop(&mut self) {
        if self.injected_python_env {
            std::env::remove_var("CEMP_RFEM_PYTHON_EXE");
        }
        #[cfg(debug_assertions)]
        {
            let _ = set_test_approval_signing_key(None);
        }
        #[cfg(not(debug_assertions))]
        {
            std::env::remove_var("CEMP_RFEM_APPROVAL_KEY");
        }
    }
}

#[tokio::test]
async fn test_locate_python_and_worker_script() {
    let _guard = ENV_LOCK.lock().await;
    let worker_script = locate_rfem_worker_script();
    assert!(
        worker_script.is_some(),
        "cemp_rfem_worker.py script should be located"
    );
    let s = worker_script.unwrap();
    assert!(
        s.is_file(),
        "Located worker script must be an existing file"
    );

    if !cfg!(windows) {
        // RFEM 6 installation and bundled python are Windows-specific.
        return;
    }

    // When present via CEMP_RFEM_PYTHON_EXE or approved Dlubal vendor install,
    // the located interpreter must pass file validation; unscoped PATH fallback is forbidden.
    if let Some(p) = locate_rfem_python_exe() {
        assert!(p.is_file(), "Located python path must be an existing file");
    }
}

#[test]
fn test_parse_python_operation_response() {
    let op_resp = r#"{"protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0}, "correlation_id": "c-3", "message": {"kind": "operation_response", "body": {"capability_id": "rfem.health", "state": "succeeded", "verification_level": "ContractVerified", "data": {"status": "PROCESS_NOT_RUNNING", "installed": true, "rfem_executable": "D:\\Dlubal\\RFEM 6.16\\bin\\RFEM6.exe", "process_running": false, "grpc_port_reachable": false, "grpc_endpoint": "127.0.0.1:9000", "api_key_configured": false, "key_source": "NONE", "details": "RFEM 6 is installed, but the RFEM6.exe process is not currently running. Please launch RFEM 6."}}}, "operation_id": "op-1"}"#;

    let res: Result<cemp_adapter_api::WorkerMessageEnvelope, _> =
        cemp_adapter_api::WorkerMessageEnvelope::from_jsonl_frame(op_resp, 1024 * 1024, &[]);
    match &res {
        Ok(env) => println!("OP SUCCESS: {env:?}"),
        Err(e) => println!("OP ERROR: {e:?}"),
    }
    assert!(res.is_ok(), "Operation response failed: {res:?}");

    let inspect_resp = r#"{"protocol_version": {"protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0}, "correlation_id": "c-1", "message": {"kind": "operation_response", "body": {"capability_id": "rfem.model.inspect", "state": "succeeded", "verification_level": "ContractVerified", "data": {"metadata": {"model_name": "RFEM Test Frame", "model_id": "MOCK-001", "unit_system": "MetricSI", "coordinate_system": "cartesian_z_up", "gravity_direction": [0.0, 0.0, -1.0], "software_source": "RFEM 6.16 (Mock)", "comment": "Mock model for automated verification"}, "nodes": [{"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}, "support_id": 1}, {"id": 2, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}}, {"id": 3, "x": {"value": 5.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}}, {"id": 4, "x": {"value": 5.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}, "support_id": 2}], "lines": [{"id": 1, "line_type": "line", "node_ids": [1, 2]}, {"id": 2, "line_type": "line", "node_ids": [2, 3]}, {"id": 3, "line_type": "line", "node_ids": [3, 4]}], "materials": [{"id": 1, "name": "S235", "category": "steel", "elastic_modulus": {"value": 210000000000.0, "unit": "Pa"}, "shear_modulus": {"value": 81000000000.0, "unit": "Pa"}, "poisson_ratio": 0.3, "unit_weight": {"value": 78500.0, "unit": "N/m³"}, "density": {"value": 7850.0, "unit": "kg/m³"}, "yield_strength": {"value": 235000000.0, "unit": "Pa"}, "ultimate_strength": {"value": 360000000.0, "unit": "Pa"}}], "cross_sections": [{"id": 1, "name": "HEB 200", "shape_type": "I-Section", "material_id": 1, "area": {"value": 0.00781, "unit": "m\u00b2"}, "moment_of_inertia_y": {"value": 5.696e-05, "unit": "m\u2074"}, "moment_of_inertia_z": {"value": 2.003e-05, "unit": "m\u2074"}, "torsion_constant": {"value": 5.928e-07, "unit": "m\u2074"}}], "members": [{"id": 1, "line_id": 1, "member_type": "column", "section_id": 1, "rotation_angle_rad": 0.0}, {"id": 2, "line_id": 2, "member_type": "beam", "section_id": 1, "rotation_angle_rad": 0.0}, {"id": 3, "line_id": 3, "member_type": "column", "section_id": 1, "rotation_angle_rad": 0.0}], "nodal_supports": [{"id": 1, "node_ids": [1], "translation_x": {"type": "fixed"}, "translation_y": {"type": "fixed"}, "translation_z": {"type": "fixed"}, "rotation_x": {"type": "fixed"}, "rotation_y": {"type": "fixed"}, "rotation_z": {"type": "fixed"}}, {"id": 2, "node_ids": [4], "translation_x": {"type": "fixed"}, "translation_y": {"type": "fixed"}, "translation_z": {"type": "fixed"}, "rotation_x": {"type": "fixed"}, "rotation_y": {"type": "fixed"}, "rotation_z": {"type": "fixed"}}], "member_hinges": [], "static_analysis_settings": [{"id": 1, "name": "Linear Static", "analysis_type": "geometrically_linear", "max_iterations": 100}], "load_cases": [{"id": 1, "name": "Self-weight", "action_category": "permanent", "self_weight_active": true, "self_weight_factor": [0.0, 0.0, -1.0], "static_analysis_setting_id": 1}], "load_combinations": [{"id": 1, "name": "ULS 1", "combination_type": "uls", "items": [{"load_case_id": 1, "factor": 1.35}]}]}}}, "operation_id": "op-1"}"#;

    let res_inspect: Result<cemp_adapter_api::WorkerMessageEnvelope, _> =
        cemp_adapter_api::WorkerMessageEnvelope::from_jsonl_frame(inspect_resp, 1024 * 1024, &[]);
    assert!(
        res_inspect.is_ok(),
        "Inspect response envelope parse failed: {res_inspect:?}"
    );
}

#[test]
fn test_rfem_worker_spec_validation() {
    let td = tempdir().expect("tempdir");
    let python_exe =
        locate_rfem_python_exe().unwrap_or_else(|| PathBuf::from(DEFAULT_RFEM_6_16_PYTHON_EXE));
    let worker_script = locate_rfem_worker_script()
        .unwrap_or_else(|| PathBuf::from("workers/rfem-python/cemp_rfem_worker.py"));

    let spec = build_rfem_worker_spec(&python_exe, &worker_script, td.path());
    assert_eq!(spec.worker_id, RFEM_WORKER_ID);
    assert_eq!(spec.allowed_capabilities.len(), 10);

    let cap_ids: Vec<&str> = spec
        .allowed_capabilities
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert!(cap_ids.contains(&CAP_RFEM_HEALTH));
    assert!(cap_ids.contains(&CAP_RFEM_APPLICATION_INFO));
    assert!(cap_ids.contains(&CAP_RFEM_MODEL_INSPECT));
    assert!(cap_ids.contains(&CAP_RFEM_MODEL_MUTATE));
    assert!(cap_ids.contains(&CAP_RFEM_ANALYSIS_RUN));
    assert!(cap_ids.contains(&CAP_RFEM_ANALYSIS_RECONCILE));
    assert!(cap_ids.contains(&CAP_RFEM_RESULTS_PREVIEW));
    assert!(cap_ids.contains(&CAP_RFEM_RESULTS_EXTRACT));
    assert!(cap_ids.contains(&CAP_RFEM_DYNAMIC_RESULTS_EXTRACT));
    assert!(cap_ids.contains(&CAP_RFEM_MODEL_EXPORT));

    assert!(
        spec.validate().is_ok(),
        "RFEM worker spec must pass validation"
    );
}

#[tokio::test]
async fn test_rfem_health_workflow_execution() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    let params = RfemHealthParams::default();

    let result = get_rfem_health_workflow(td.path(), &params).await;
    match &result {
        Ok(report) => {
            assert_eq!(report.grpc_endpoint, "127.0.0.1:9000");
            assert!(
                [
                    "READY",
                    "PROCESS_NOT_RUNNING",
                    "GRPC_PORT_UNREACHABLE",
                    "API_KEY_MISSING",
                    "NOT_INSTALLED"
                ]
                .contains(&report.status.as_str()),
                "Status '{}' should be one of the documented diagnostic states",
                report.status
            );
        }
        Err(e) => {
            println!("HEALTH WORKFLOW ERROR: {e:?}");
            panic!("Health workflow failed: {e:?}");
        }
    }
}

#[tokio::test]
async fn test_rfem_application_info_mock_execution() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    std::env::set_var("CEMP_TEST_MOCK_APPLICATION_INFO", "1");

    let params = RfemApplicationInfoParams::default();
    let result = get_rfem_application_info_workflow(td.path(), &params).await;
    std::env::remove_var("CEMP_TEST_MOCK_APPLICATION_INFO");

    assert!(
        result.is_ok(),
        "Application info mock workflow should succeed: {result:?}"
    );
    let report = result.unwrap();
    assert_eq!(report.name, "RFEM 6");
    assert_eq!(report.version, "6.16");
    assert!(report.is_server_instance);
}

#[tokio::test]
async fn test_rfem_application_info_unreachable_when_not_running() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    std::env::remove_var("CEMP_TEST_MOCK_APPLICATION_INFO");

    let params = RfemApplicationInfoParams::default();
    let result = get_rfem_application_info_workflow(td.path(), &params).await;

    // Since RFEM is not running on this test machine, it must return an honest diagnostic error
    match result {
        Ok(report) => {
            // If RFEM happened to be running live, report must be valid
            assert!(!report.name.is_empty());
        }
        Err(RfemWorkflowError::OperationFailed { code, message }) => {
            assert!(
                code == "ERR_PROCESS_NOT_RUNNING"
                    || code == "ERR_GRPC_PORT_UNREACHABLE"
                    || code == "ERR_API_KEY_MISSING"
                    || code == "ERR_APPLICATION_UNAVAILABLE"
                    || code == "ERR_CONNECTION_FAILED"
                    || code == "ERR_RFEM_CLIENT_BUSY"
                    || code == "ERR_NOT_INSTALLED",
                "Error code '{code}' must be one of the typed diagnostic failure codes"
            );
            assert!(!message.is_empty());
        }
        Err(other) => panic!("Unexpected workflow error: {other:?}"),
    }
}

#[tokio::test]
async fn test_rfem_secret_redaction_in_health_report() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    let secret = "AK-super_secret_test_key_999";
    std::env::set_var("DLUBAL_API_KEY", secret);

    let params = RfemHealthParams::default();
    let result = get_rfem_health_workflow(td.path(), &params).await;
    std::env::remove_var("DLUBAL_API_KEY");

    assert!(result.is_ok());
    let report = result.unwrap();
    assert!(report.api_key_configured);
    assert_eq!(report.key_source, "ENVIRONMENT");

    // The secret key value must NEVER be present anywhere in report fields
    let serialized = serde_json::to_string(&report).unwrap();
    assert!(
        !serialized.contains(secret),
        "Secret API key value must never appear in serialized health report"
    );
}

#[tokio::test]
async fn test_rfem_inspect_model_mock_workflow() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    std::env::set_var("CEMP_TEST_MOCK_MODEL_INSPECT", "1");

    let params = RfemInspectModelParams::default();
    let result = inspect_rfem_model_workflow(td.path(), &params).await;
    std::env::remove_var("CEMP_TEST_MOCK_MODEL_INSPECT");

    assert!(
        result.is_ok(),
        "Model inspect mock workflow should succeed: {result:?}"
    );
    let report = result.unwrap();
    assert_eq!(report.model.base.metadata.model_name, "RFEM Test Frame");
    assert_eq!(report.summary.node_count, 4);
    assert_eq!(report.summary.line_count, 3);
    assert_eq!(report.summary.member_count, 3);
    assert_eq!(report.summary.material_count, 1);
    assert_eq!(report.summary.cross_section_count, 1);
    assert_eq!(report.summary.nodal_support_count, 2);
    assert_eq!(report.summary.load_case_count, 1);
    assert!(report.validation_passed);
    assert!(report.diagnostics.is_empty());

    let bbox = report.summary.bounding_box_meters.unwrap();
    assert_eq!(bbox, [0.0, 0.0, 0.0, 5.0, 0.0, 3.5]);
}

#[tokio::test]
async fn test_rfem_inspect_model_unreachable_when_not_running() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    std::env::remove_var("CEMP_TEST_MOCK_MODEL_INSPECT");

    let params = RfemInspectModelParams::default();
    let result = inspect_rfem_model_workflow(td.path(), &params).await;

    match result {
        Ok(report) => {
            // If RFEM is live with an open model
            assert!(!report.model.base.metadata.model_name.is_empty());
        }
        Err(RfemWorkflowError::OperationFailed { code, message }) => {
            assert!(
                code == "ERR_PROCESS_NOT_RUNNING"
                    || code == "ERR_GRPC_PORT_UNREACHABLE"
                    || code == "ERR_API_KEY_MISSING"
                    || code == "ERR_NO_ACTIVE_MODEL"
                    || code == "ERR_MODEL_INSPECT_FAILED"
                    || code == "ERR_CONNECTION_FAILED"
                    || code == "ERR_RFEM_CLIENT_BUSY"
                    || code == "ERR_NOT_INSTALLED",
                "Error code '{code}' must be one of the typed diagnostic failure codes"
            );
            assert!(!message.is_empty());
        }
        Err(other) => panic!("Unexpected workflow error: {other:?}"),
    }
}

#[test]
fn test_validate_rfem_endpoint() {
    // Valid loopback endpoints
    assert!(validate_rfem_endpoint(Some("127.0.0.1"), Some(9000)).is_ok());
    assert!(validate_rfem_endpoint(Some("127.0.0.2"), Some(8080)).is_ok());
    assert!(validate_rfem_endpoint(Some("localhost"), Some(9000)).is_ok());
    assert!(validate_rfem_endpoint(Some("::1"), Some(9000)).is_ok());
    assert!(validate_rfem_endpoint(Some("[::1]"), Some(9000)).is_ok());
    assert!(validate_rfem_endpoint(None, None).is_ok());

    // Blocked non-loopback endpoints
    assert!(validate_rfem_endpoint(Some("192.168.1.100"), Some(9000)).is_err());
    assert!(validate_rfem_endpoint(Some("8.8.8.8"), Some(9000)).is_err());
    assert!(validate_rfem_endpoint(Some("example.com"), Some(9000)).is_err());
    assert!(validate_rfem_endpoint(Some("rfem.corp"), Some(9000)).is_err());

    // Blocked invalid ports
    assert!(validate_rfem_endpoint(Some("127.0.0.1"), Some(0)).is_err());

    // Blocked malformed hosts
    assert!(validate_rfem_endpoint(Some("user@127.0.0.1"), Some(9000)).is_err());
    assert!(validate_rfem_endpoint(Some("127.0.0.1/path"), Some(9000)).is_err());
    assert!(validate_rfem_endpoint(Some(""), Some(9000)).is_err());
}

#[tokio::test]
async fn test_rfem_workflows_reject_non_loopback_endpoints() {
    let td = tempdir().expect("tempdir");
    let remote_params = RfemHealthParams {
        host: Some("192.168.1.100".to_string()),
        port: Some(9000),
    };

    let result = get_rfem_health_workflow(td.path(), &remote_params).await;
    assert!(matches!(
        result,
        Err(RfemWorkflowError::EndpointSecurity(_))
    ));

    let remote_inspect = RfemInspectModelParams {
        host: Some("evil-host.com".to_string()),
        port: Some(9000),
    };
    let inspect_result = inspect_rfem_model_workflow(td.path(), &remote_inspect).await;
    assert!(matches!(
        inspect_result,
        Err(RfemWorkflowError::EndpointSecurity(_))
    ));
}

#[tokio::test]
async fn test_independent_rfem_model_property_verification() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    std::env::set_var("CEMP_TEST_MOCK_MODEL_INSPECT", "1");

    let params = RfemInspectModelParams::default();
    let result = inspect_rfem_model_workflow(td.path(), &params).await;
    std::env::remove_var("CEMP_TEST_MOCK_MODEL_INSPECT");

    assert!(result.is_ok(), "Inspect workflow must succeed in mock mode");
    let report = result.unwrap();

    // 1. Independent Material Property Verification
    assert_eq!(report.model.base.materials.len(), 1);
    let mat = &report.model.base.materials[0];
    assert_eq!(mat.name, "S235");
    assert_eq!(mat.category, cemp_structural::MaterialCategory::Steel);
    assert!((mat.elastic_modulus.value() - 2.1e11).abs() < 1e-3);
    assert!((mat.poisson_ratio.value() - 0.3).abs() < 1e-6);
    assert!((mat.unit_weight.value() - 78500.0).abs() < 1e-3);
    if let Some(density) = &mat.density {
        assert!((density.value() - 7850.0).abs() < 1e-3);
    }

    // 2. Independent Section Property Verification
    assert_eq!(report.model.base.cross_sections.len(), 1);
    let sec = &report.model.base.cross_sections[0];
    assert_eq!(sec.name, "HEB 200");
    assert!((sec.area.value() - 0.00781).abs() < 1e-6);
    assert!((sec.moment_of_inertia_y.value() - 5.696e-5).abs() < 1e-8);
    assert!((sec.moment_of_inertia_z.value() - 2.003e-5).abs() < 1e-8);
    assert!((sec.torsion_constant.value() - 5.928e-7).abs() < 1e-10);

    // 3. Independent Support Verification (Fixed vs Pinned)
    assert_eq!(report.model.base.nodal_supports.len(), 2);
    let sup1 = &report.model.base.nodal_supports[0]; // Fully fixed
    assert_eq!(sup1.translation_x, TranslationalDofBehavior::Fixed);
    assert_eq!(sup1.translation_y, TranslationalDofBehavior::Fixed);
    assert_eq!(sup1.translation_z, TranslationalDofBehavior::Fixed);
    assert_eq!(sup1.rotation_x, RotationalDofBehavior::Fixed);
    assert_eq!(sup1.rotation_y, RotationalDofBehavior::Fixed);
    assert_eq!(sup1.rotation_z, RotationalDofBehavior::Fixed);

    let sup2 = &report.model.base.nodal_supports[1]; // Pinned (translation fixed, rotation free)
    assert_eq!(sup2.translation_x, TranslationalDofBehavior::Fixed);
    assert_eq!(sup2.translation_y, TranslationalDofBehavior::Fixed);
    assert_eq!(sup2.translation_z, TranslationalDofBehavior::Fixed);
    assert_eq!(sup2.rotation_x, RotationalDofBehavior::Free);
    assert_eq!(sup2.rotation_y, RotationalDofBehavior::Free);
    assert_eq!(sup2.rotation_z, RotationalDofBehavior::Free);

    // 4. Independent Geometry and Bounding Box Verification
    let bbox = report
        .summary
        .bounding_box_meters
        .expect("Bounding box must be present");
    assert_eq!(bbox, [0.0, 0.0, 0.0, 5.0, 0.0, 3.5]);
}

fn create_valid_test_portal_frame() -> StructuralModel {
    StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "Test Portal Frame".to_string(),
            model_id: Some("PORTAL-M63".to_string()),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some("RFEM 6.16".to_string()),
            comment: Some("M6.3 test portal frame model".to_string()),
        },
        nodes: vec![
            StructuralNode {
                id: 1,
                x: Length::meters(0.0),
                y: Length::meters(0.0),
                z: Length::meters(0.0),
                support_id: Some(1),
                comment: None,
            },
            StructuralNode {
                id: 2,
                x: Length::meters(0.0),
                y: Length::meters(0.0),
                z: Length::meters(3.5),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 3,
                x: Length::meters(5.0),
                y: Length::meters(0.0),
                z: Length::meters(3.5),
                support_id: None,
                comment: None,
            },
            StructuralNode {
                id: 4,
                x: Length::meters(5.0),
                y: Length::meters(0.0),
                z: Length::meters(0.0),
                support_id: Some(2),
                comment: None,
            },
        ],
        lines: vec![
            StructuralLine {
                id: 1,
                line_type: LineType::Line,
                node_ids: vec![1, 2],
                comment: None,
            },
            StructuralLine {
                id: 2,
                line_type: LineType::Line,
                node_ids: vec![2, 3],
                comment: None,
            },
            StructuralLine {
                id: 3,
                line_type: LineType::Line,
                node_ids: vec![3, 4],
                comment: None,
            },
        ],
        materials: vec![StructuralMaterial {
            id: 1,
            name: "S235".to_string(),
            category: MaterialCategory::Steel,
            elastic_modulus: Stress::pascals(2.1e11),
            shear_modulus: Some(Stress::pascals(8.1e10)),
            poisson_ratio: PoissonRatio::try_new(0.3).unwrap(),
            unit_weight: SpecificWeight::newton_per_cubic_meter(78500.0),
            density: Some(Density::kilogram_per_cubic_meter(7850.0)),
            thermal_expansion_coefficient: Some(ThermalExpansion::per_kelvin(1.2e-5)),
            yield_strength: Some(Stress::pascals(2.35e8)),
            ultimate_strength: Some(Stress::pascals(3.6e8)),
            comment: None,
        }],
        cross_sections: vec![StructuralCrossSection {
            id: 1,
            name: "HEB 200".to_string(),
            shape_type: "I-Section".to_string(),
            material_id: 1,
            area: Area::square_meters(0.00781),
            depth_m: None,
            breadth_m: None,
            shear_area_y: Some(Area::square_meters(0.003)),
            shear_area_z: Some(Area::square_meters(0.003)),
            moment_of_inertia_y: SecondMomentOfArea::meters4(5.696e-5),
            moment_of_inertia_z: SecondMomentOfArea::meters4(2.003e-5),
            torsion_constant: SecondMomentOfArea::meters4(5.928e-7),
            comment: None,
        }],
        member_hinges: vec![StructuralMemberHinge {
            id: 1,
            axial_x: TranslationalDofBehavior::Fixed,
            shear_y: TranslationalDofBehavior::Fixed,
            shear_z: TranslationalDofBehavior::Fixed,
            torsion_x: RotationalDofBehavior::Fixed,
            bending_y: RotationalDofBehavior::Free,
            bending_z: RotationalDofBehavior::Free,
            comment: None,
        }],
        members: vec![
            StructuralMember {
                id: 1,
                line_id: 1,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: Angle::radians(0.0),
                comment: None,
            },
            StructuralMember {
                id: 2,
                line_id: 2,
                member_type: MemberType::Beam,
                section_id: 1,
                start_hinge_id: Some(1),
                end_hinge_id: Some(1),
                rotation_angle_rad: Angle::radians(0.0),
                comment: None,
            },
            StructuralMember {
                id: 3,
                line_id: 3,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: Angle::radians(0.0),
                comment: None,
            },
        ],
        nodal_supports: vec![
            StructuralNodalSupport {
                id: 1,
                node_ids: vec![1],
                translation_x: TranslationalDofBehavior::Fixed,
                translation_y: TranslationalDofBehavior::Fixed,
                translation_z: TranslationalDofBehavior::Fixed,
                rotation_x: RotationalDofBehavior::Fixed,
                rotation_y: RotationalDofBehavior::Fixed,
                rotation_z: RotationalDofBehavior::Fixed,
                comment: None,
            },
            StructuralNodalSupport {
                id: 2,
                node_ids: vec![4],
                translation_x: TranslationalDofBehavior::Fixed,
                translation_y: TranslationalDofBehavior::Fixed,
                translation_z: TranslationalDofBehavior::Fixed,
                rotation_x: RotationalDofBehavior::Free,
                rotation_y: RotationalDofBehavior::Free,
                rotation_z: RotationalDofBehavior::Free,
                comment: None,
            },
        ],
        static_analysis_settings: vec![StructuralStaticAnalysisSettings {
            id: 1,
            name: "Linear Static".to_string(),
            analysis_type: StaticAnalysisType::GeometricallyLinear,
            max_iterations: 100,
            comment: None,
        }],
        load_cases: vec![
            StructuralLoadCase {
                id: 1,
                name: "Self-weight".to_string(),
                action_category: LoadActionCategory::Permanent,
                self_weight_active: true,
                self_weight_factor: [
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(-1.0).unwrap(),
                ],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
            StructuralLoadCase {
                id: 2,
                name: "Imposed Load".to_string(),
                action_category: LoadActionCategory::Variable,
                self_weight_active: false,
                self_weight_factor: [
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(0.0).unwrap(),
                    FiniteFactor::try_new(0.0).unwrap(),
                ],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
        ],
        load_combinations: vec![StructuralLoadCombination {
            id: 1,
            name: "ULS 1".to_string(),
            combination_type: CombinationType::Uls,
            items: vec![
                LoadCombinationItem {
                    load_case_id: 1,
                    factor: FiniteFactor::try_new(1.35).unwrap(),
                },
                LoadCombinationItem {
                    load_case_id: 2,
                    factor: FiniteFactor::try_new(1.5).unwrap(),
                },
            ],
            comment: None,
        }],
        nodal_forces: vec![StructuralNodalForce {
            id: 1,
            load_case_id: 2,
            node_id: 2,
            fx: Force::newtons(10000.0),
            fy: Force::newtons(0.0),
            fz: Force::newtons(0.0),
            comment: None,
        }],
        nodal_moments: vec![StructuralNodalMoment {
            id: 1,
            load_case_id: 2,
            node_id: 3,
            mx: Moment::newton_meters(0.0),
            my: Moment::newton_meters(5000.0),
            mz: Moment::newton_meters(0.0),
            comment: None,
        }],
        member_loads: vec![StructuralMemberUniformLoad {
            id: 1,
            member_id: 2,
            load_case_id: 2,
            direction: LoadDirection::GlobalZ,
            magnitude: ForcePerLength::newtons_per_meter(-15000.0),
            comment: None,
        }],
    }
}

#[tokio::test]
async fn test_rfem_model_preview_workflow_generates_token() {
    let _env = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    let model = create_valid_test_portal_frame();
    let params = RfemModelPreviewParams {
        model: Some(model.into()),
        model_file: None,
        target_model_name: "CEMP_M6_3_Preview_Frame".to_string(),
        project_id: Some("PRJ-M63".to_string()),
        revision: Some("REV-1".to_string()),
        host: None,
        port: None,
    };

    let result = preview_rfem_model_workflow(td.path(), &params);
    assert!(
        result.is_ok(),
        "Preview workflow must succeed for valid model"
    );
    let report = result.unwrap();

    assert_eq!(report.target_model_name, "CEMP_M6_3_Preview_Frame");
    assert_eq!(report.project_id, "PRJ-M63");
    assert_eq!(report.revision, "REV-1");
    assert!(report.validation_passed);
    assert!(report.diagnostics.is_empty());
    assert_eq!(report.estimated_core_requests, 15);
    assert_eq!(report.summary.node_count, 4);
    assert_eq!(report.summary.member_count, 3);
    assert_eq!(report.summary.nodal_force_count, 1);
    assert_eq!(report.summary.nodal_moment_count, 1);
    assert_eq!(report.summary.member_load_count, 1);

    // Verify cryptographic approval token integrity
    assert_eq!(
        report.approval_token.target_model_name,
        "CEMP_M6_3_Preview_Frame"
    );
    assert_eq!(report.approval_token.plan_hash, report.plan_hash);
    assert!(report
        .approval_token
        .verify(
            &report.plan_hash,
            &report.target_model_name,
            &report.project_id,
            &report.revision,
            &report.approval_token.endpoint,
            report.estimated_core_requests,
        )
        .is_ok());
}

#[test]
fn test_rfem_model_preview_workflow_rejects_empty_target_or_invalid_model() {
    let td = tempdir().expect("tempdir");
    let valid_model = create_valid_test_portal_frame();

    // 1. Rejects empty target name
    let empty_target_params = RfemModelPreviewParams {
        model: Some(valid_model.clone().into()),
        model_file: None,
        target_model_name: "   ".to_string(),
        project_id: None,
        revision: None,
        host: None,
        port: None,
    };
    let res = preview_rfem_model_workflow(td.path(), &empty_target_params);
    assert!(matches!(res, Err(RfemWorkflowError::ModelValidation(_))));

    // 2. Rejects invalid structural model (e.g. member referencing missing line)
    let mut invalid_model = valid_model;
    invalid_model.members[0].line_id = 999; // Non-existent line ID
    let invalid_model_params = RfemModelPreviewParams {
        model: Some(invalid_model.into()),
        model_file: None,
        target_model_name: "ValidName".to_string(),
        project_id: None,
        revision: None,
        host: None,
        port: None,
    };
    let res_invalid = preview_rfem_model_workflow(td.path(), &invalid_model_params);
    assert!(matches!(
        res_invalid,
        Err(RfemWorkflowError::ModelValidation(_))
    ));
}

#[tokio::test]
async fn test_rfem_model_apply_enforces_approval_and_token_integrity() {
    if !cfg!(windows) {
        return;
    }
    let _env = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    let model = create_valid_test_portal_frame();
    let preview_params = RfemModelPreviewParams {
        model: Some(model.clone().into()),
        model_file: None,
        target_model_name: "CEMP_Token_Test".to_string(),
        project_id: None,
        revision: None,
        host: None,
        port: None,
    };
    let preview = preview_rfem_model_workflow(td.path(), &preview_params).expect("preview");

    // 1. Rejects if approved is false
    let unapproved_params = RfemModelApplyParams {
        model: Some(model.clone().into()),
        model_file: None,
        target_model_name: "CEMP_Token_Test".to_string(),
        approved: false,
        approval_token: preview.approval_token.clone(),
        project_id: None,
        revision: None,
        host: None,
        port: None,
        client_authorization_reference: None,
    };
    let res_unapproved = apply_rfem_model_workflow(td.path(), &unapproved_params).await;
    assert!(matches!(
        res_unapproved,
        Err(RfemWorkflowError::ApprovalRequired)
    ));

    // 2. Rejects tampered model (coordinates modified -> plan hash mismatch)
    let mut tampered_model = model.clone();
    tampered_model.nodes[0].z = Length::meters(99.0);
    let tampered_model_params = RfemModelApplyParams {
        model: Some(tampered_model.into()),
        model_file: None,
        target_model_name: "CEMP_Token_Test".to_string(),
        approved: true,
        approval_token: preview.approval_token.clone(),
        project_id: None,
        revision: None,
        host: None,
        port: None,
        client_authorization_reference: None,
    };
    let res_tampered_model = apply_rfem_model_workflow(td.path(), &tampered_model_params).await;
    assert!(matches!(
        res_tampered_model,
        Err(RfemWorkflowError::InvalidApprovalToken(_))
    ));

    // 3. Rejects tampered signature in approval token
    let mut tampered_token = preview.approval_token.clone();
    tampered_token.token_signature = "tampered_signature_0000000000000000".to_string();
    let tampered_sig_params = RfemModelApplyParams {
        model: Some(model.clone().into()),
        model_file: None,
        target_model_name: "CEMP_Token_Test".to_string(),
        approved: true,
        approval_token: tampered_token,
        project_id: None,
        revision: None,
        host: None,
        port: None,
        client_authorization_reference: None,
    };
    let res_tampered_sig = apply_rfem_model_workflow(td.path(), &tampered_sig_params).await;
    assert!(matches!(
        res_tampered_sig,
        Err(RfemWorkflowError::InvalidApprovalToken(_))
    ));

    // 4. Rejects expired token
    let mut expired_token = preview.approval_token.clone();
    expired_token.expires_at_epoch_s = 1000; // expired in 1970
    let expired_params = RfemModelApplyParams {
        model: Some(model.into()),
        model_file: None,
        target_model_name: "CEMP_Token_Test".to_string(),
        approved: true,
        approval_token: expired_token,
        project_id: None,
        revision: None,
        host: None,
        port: None,
        client_authorization_reference: None,
    };
    let res_expired = apply_rfem_model_workflow(td.path(), &expired_params).await;
    assert!(matches!(
        res_expired,
        Err(RfemWorkflowError::InvalidApprovalToken(_))
    ));
}

#[tokio::test]
async fn test_rfem_model_apply_mock_workflow_execution() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    std::env::set_var("CEMP_TEST_MOCK_MODEL_CREATE", "1");

    let model = create_valid_test_portal_frame();
    let preview_params = RfemModelPreviewParams {
        model: Some(model.clone().into()),
        model_file: None,
        target_model_name: "CEMP_M6_3_Mock_Portal".to_string(),
        project_id: Some("PRJ-M63".to_string()),
        revision: Some("REV-1".to_string()),
        host: None,
        port: None,
    };
    let preview = preview_rfem_model_workflow(td.path(), &preview_params).expect("preview");

    let apply_params = RfemModelApplyParams {
        model: Some(model.into()),
        model_file: None,
        target_model_name: "CEMP_M6_3_Mock_Portal".to_string(),
        approved: true,
        approval_token: preview.approval_token,
        project_id: Some("PRJ-M63".to_string()),
        revision: Some("REV-1".to_string()),
        host: None,
        port: None,
        client_authorization_reference: Some("mock-client-ref".to_string()),
    };

    let result = apply_rfem_model_workflow(td.path(), &apply_params).await;
    std::env::remove_var("CEMP_TEST_MOCK_MODEL_CREATE");

    assert!(
        result.is_ok(),
        "Apply mock workflow must succeed: {result:?}"
    );
    let report = result.unwrap();

    assert_eq!(report.status, "MOCK_VERIFIED");
    assert_eq!(report.execution_mode, "mock");
    assert_eq!(report.target_model_name, "CEMP_M6_3_Mock_Portal");
    assert_eq!(report.project_id, "PRJ-M63");
    assert_eq!(report.revision, "REV-1");
    assert_eq!(report.core_requests_consumed, 0);
    assert_eq!(report.verification.status, "VERIFIED_MATCH");
    assert!(report.verification.discrepancies.is_empty());

    // Verify entity counts created and reported
    assert_eq!(report.created_counts.get("nodes"), Some(&4));
    assert_eq!(report.created_counts.get("lines"), Some(&3));
    assert_eq!(report.created_counts.get("materials"), Some(&1));
    assert_eq!(report.created_counts.get("cross_sections"), Some(&1));
    assert_eq!(report.created_counts.get("members"), Some(&3));
    assert_eq!(report.created_counts.get("nodal_supports"), Some(&2));
    assert_eq!(report.created_counts.get("member_hinges"), Some(&1));
    assert_eq!(
        report.created_counts.get("static_analysis_settings"),
        Some(&1)
    );
    assert_eq!(report.created_counts.get("load_cases"), Some(&2));
    assert_eq!(report.created_counts.get("load_combinations"), Some(&1));
    assert_eq!(report.created_counts.get("nodal_forces"), Some(&1));
    assert_eq!(report.created_counts.get("nodal_moments"), Some(&1));
    assert_eq!(report.created_counts.get("member_loads"), Some(&1));
}

#[test]
fn test_rfc4231_hmac_sha256_vector_1() {
    // RFC 4231 Test Case 1:
    // Key  = 0x0b repeated 20 times (20 bytes)
    // Data = "Hi There"
    // Digest = b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7
    let key = vec![0x0bu8; 20];
    let data = b"Hi There";
    let computed = hmac_sha256(&key, data);
    assert_eq!(
        hex::encode(computed),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
}

#[tokio::test]
async fn test_approval_token_replay_attack_prevention() {
    let _env = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");
    let model = create_valid_test_portal_frame();
    let preview_params = RfemModelPreviewParams {
        model: Some(model.clone().into()),
        model_file: None,
        target_model_name: "CEMP_Replay_Test".to_string(),
        project_id: Some("PRJ-SEC".to_string()),
        revision: Some("REV-A".to_string()),
        host: None,
        port: None,
    };
    let preview = preview_rfem_model_workflow(td.path(), &preview_params).expect("preview");

    // First consumption of nonce succeeds
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), &preview.approval_token.nonce).is_ok());

    // Immediate second consumption with same nonce must be rejected (replay attack)
    let second_attempt =
        ApprovalLedger::consume_nonce(Some(td.path()), &preview.approval_token.nonce);
    assert!(
        second_attempt.is_err(),
        "Second consumption of same nonce must fail as replay"
    );
    let err_msg = second_attempt.err().unwrap();
    assert!(
        err_msg.to_lowercase().contains("replay attack"),
        "Error message must specify replay attack: {err_msg}"
    );
}

#[tokio::test]
async fn test_approval_token_tampering_and_clock_skew() {
    let _env = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let plan_hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let target_name = "ModelTest";
    let project_id = "PRJ-01";
    let revision = "REV-1";
    let endpoint = "127.0.0.1:9000";
    let est_requests = 15;

    let token = RfemModelApprovalToken::generate(
        plan_hash,
        target_name,
        project_id,
        revision,
        endpoint,
        est_requests,
        3600,
    )
    .expect("generate token");

    // 1. Valid token passes
    assert!(token
        .verify(
            plan_hash,
            target_name,
            project_id,
            revision,
            endpoint,
            est_requests
        )
        .is_ok());

    // 2. Tampered endpoint fails
    assert!(token
        .verify(
            plan_hash,
            target_name,
            project_id,
            revision,
            "127.0.0.1:9001",
            est_requests
        )
        .is_err());

    // 3. Tampered estimated core requests fails
    assert!(token
        .verify(
            plan_hash,
            target_name,
            project_id,
            revision,
            endpoint,
            est_requests + 1
        )
        .is_err());

    // 4. Tampered plan hash fails
    assert!(token
        .verify(
            "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
            target_name,
            project_id,
            revision,
            endpoint,
            est_requests
        )
        .is_err());

    // 5. Tampered target name fails
    assert!(token
        .verify(
            plan_hash,
            "OtherName",
            project_id,
            revision,
            endpoint,
            est_requests
        )
        .is_err());

    // 6. Token issued in future (> 5s clock skew) fails
    let mut future_token = token.clone();
    future_token.issued_at_epoch_s += 120; // 2 minutes in future
    assert!(future_token
        .verify(
            plan_hash,
            target_name,
            project_id,
            revision,
            endpoint,
            est_requests
        )
        .is_err());
}

#[tokio::test]
async fn test_signing_key_fails_closed_when_invalid() {
    let _guard = ENV_LOCK.lock().await;
    let _ = set_test_approval_signing_key(None);
    let prev_platform_key = std::env::var_os("CEMP_APPROVAL_KEY");
    std::env::remove_var("CEMP_APPROVAL_KEY");
    std::env::set_var("CEMP_RFEM_APPROVAL_KEY", "short_key_under_32_bytes");
    let res = cemp_mcp::workers::rfem::get_approval_signing_key();
    assert!(res.is_err());
    assert!(res.unwrap_err().contains("too short"));
    std::env::remove_var("CEMP_RFEM_APPROVAL_KEY");
    if let Some(prev) = prev_platform_key {
        std::env::set_var("CEMP_APPROVAL_KEY", prev);
    }
}

#[tokio::test]
async fn test_approval_ledger_persistence_across_restart() {
    let td = tempdir().expect("tempdir");
    let nonce = "a1b2c3d4e5f67890123456789abcdef0";

    // 1. First consumption succeeds
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), nonce).is_ok());

    // 2. Ledger file must exist on disk and be valid JSON
    let ledger_path = td.path().join(".cemp").join("rfem_approval_ledger.json");
    assert!(ledger_path.exists(), "Ledger file must be persisted");
    let content = std::fs::read_to_string(&ledger_path).expect("read ledger");
    let json: serde_json::Value = serde_json::from_str(&content).expect("valid json");
    assert_eq!(json["version"], 1);
    assert_eq!(json["ledger_id"], "cemp.rfem.approval_ledger");
    assert!(json["consumed_nonces"].get(nonce).is_some());

    // 3. Second consumption (representing a new process or restarted context) fails
    let res = ApprovalLedger::consume_nonce(Some(td.path()), nonce);
    assert!(res.is_err());
    assert!(res.unwrap_err().contains("replay attack"));
}

#[test]
fn test_approval_ledger_fails_closed_on_corrupt_json() {
    let td = tempdir().expect("tempdir");
    let cemp_dir = td.path().join(".cemp");
    std::fs::create_dir_all(&cemp_dir).expect("create .cemp");
    let ledger_path = cemp_dir.join("rfem_approval_ledger.json");
    std::fs::write(&ledger_path, b"{ this is corrupt non-json content }").expect("write corrupt");

    let nonce = "11112222333344445555666677778888";
    let res = ApprovalLedger::consume_nonce(Some(td.path()), nonce);
    assert!(res.is_err(), "Must fail closed on corrupt ledger");
    let err = res.unwrap_err();
    assert!(
        err.contains("corrupted") || err.contains("parse"),
        "Error message should mention corrupt ledger: {err}"
    );

    // Verify corrupt file was NOT overwritten or wiped
    let content = std::fs::read_to_string(&ledger_path).expect("read");
    assert_eq!(content, "{ this is corrupt non-json content }");
}

#[test]
fn test_approval_ledger_fails_closed_on_unsupported_version_or_id() {
    let td = tempdir().expect("tempdir");
    let cemp_dir = td.path().join(".cemp");
    std::fs::create_dir_all(&cemp_dir).expect("create .cemp");
    let ledger_path = cemp_dir.join("rfem_approval_ledger.json");

    // Unsupported version
    let invalid_version = serde_json::json!({
        "version": 999,
        "ledger_id": "cemp.rfem.approval_ledger",
        "updated_at_epoch_s": 1000,
        "consumed_nonces": {}
    });
    std::fs::write(&ledger_path, invalid_version.to_string()).expect("write");
    let res_v = ApprovalLedger::consume_nonce(Some(td.path()), "11112222333344445555666677778888");
    assert!(res_v.is_err());
    assert!(res_v.unwrap_err().contains("version"));

    // Unsupported ledger_id
    let invalid_id = serde_json::json!({
        "version": 1,
        "ledger_id": "untrusted_ledger",
        "updated_at_epoch_s": 1000,
        "consumed_nonces": {}
    });
    std::fs::write(&ledger_path, invalid_id.to_string()).expect("write");
    let res_id = ApprovalLedger::consume_nonce(Some(td.path()), "11112222333344445555666677778888");
    assert!(res_id.is_err());
    assert!(res_id.unwrap_err().contains("ledger identity"));
}

#[test]
fn test_approval_ledger_rejects_empty_or_malformed_nonces() {
    let td = tempdir().expect("tempdir");

    // Empty
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), "").is_err());
    // Whitespace
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), "   ").is_err());
    // Too short (< 16 chars)
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), "short").is_err());
    // Path traversal / slashes
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), "../../../evil_nonce").is_err());
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), "evil\\nonce").is_err());
    // Control characters
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), "nonce_with_\0_null").is_err());
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), "nonce_with_\n_newline").is_err());
    // Too long (> 128 chars)
    let too_long = "a".repeat(130);
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), &too_long).is_err());
}

#[tokio::test]
async fn test_approval_ledger_concurrent_consumption() {
    let td = tempdir().expect("tempdir");
    let td_path = td.path().to_path_buf();
    let nonce = "concurrent_nonce_test_1234567890ab".to_string();

    let mut handles = Vec::new();
    for _ in 0..10 {
        let path_clone = td_path.clone();
        let nonce_clone = nonce.clone();
        handles.push(tokio::spawn(async move {
            ApprovalLedger::consume_nonce(Some(&path_clone), &nonce_clone)
        }));
    }

    let mut success_count = 0;
    let mut replay_count = 0;

    for h in handles {
        match h.await.expect("join") {
            Ok(_) => success_count += 1,
            Err(e) => {
                if e.contains("replay attack") {
                    replay_count += 1;
                }
            }
        }
    }

    assert_eq!(
        success_count, 1,
        "Exactly one concurrent consumer must succeed"
    );
    assert_eq!(
        replay_count, 9,
        "All other 9 concurrent consumers must fail as replay attack"
    );
}

#[tokio::test]
async fn test_untrusted_approved_boolean_alone_cannot_authorize_mutation() {
    if !cfg!(windows) {
        return;
    }
    let td = tempdir().expect("tempdir");
    let model = create_valid_test_portal_frame();

    // Fabricated approval token with invalid HMAC signature
    let now = chrono::Utc::now().timestamp() as u64;
    let fake_token = RfemModelApprovalToken {
        token_version: "1".to_string(),
        plan_hash: "0000000000000000000000000000000000000000000000000000000000000000".to_string(),
        target_model_name: "Tampered".to_string(),
        project_id: "PRJ-FAKE".to_string(),
        revision: "REV-FAKE".to_string(),
        endpoint: "127.0.0.1:9000".to_string(),
        estimated_core_requests: 15,
        issued_at_epoch_s: now,
        expires_at_epoch_s: now + 3600,
        nonce: "fake_nonce_1234567890abcdef".to_string(),
        token_signature: "bad_signature_that_did_not_come_from_server_hmac".to_string(),
    };

    let params = RfemModelApplyParams {
        model: Some(model.into()),
        model_file: None,
        target_model_name: "Tampered".to_string(),
        approved: true, // Untrusted client flag!
        approval_token: fake_token,
        project_id: Some("PRJ-FAKE".to_string()),
        revision: Some("REV-FAKE".to_string()),
        host: None,
        port: None,
        client_authorization_reference: Some("adversary-ui".to_string()),
    };

    let result = apply_rfem_model_workflow(td.path(), &params).await;
    assert!(result.is_err(), "Must fail closed despite approved: true");
    assert!(matches!(
        result.err().unwrap(),
        RfemWorkflowError::InvalidApprovalToken(_)
    ));
}

#[tokio::test]
async fn test_signing_key_fails_closed_without_configuration() {
    let _guard = ENV_LOCK.lock().await;
    let _ = set_test_approval_signing_key(None);
    let prev_platform_key = std::env::var_os("CEMP_APPROVAL_KEY");
    std::env::remove_var("CEMP_APPROVAL_KEY");
    std::env::remove_var("CEMP_RFEM_APPROVAL_KEY");

    let res = cemp_mcp::workers::rfem::get_approval_signing_key();
    if let Some(prev) = prev_platform_key {
        std::env::set_var("CEMP_APPROVAL_KEY", prev);
    }
    assert!(
        res.is_err(),
        "Must fail closed when CEMP_RFEM_APPROVAL_KEY is unset"
    );
    let err = res.unwrap_err();
    assert!(
        err.contains("unavailable"),
        "Error message must indicate key is unavailable: {err}"
    );
}

#[tokio::test]
async fn test_harness_preview_details_structure_and_no_secrets() {
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");

    let model = create_benchmark_portal_frame();
    let preview_params = RfemModelPreviewParams {
        model: Some(model.into()),
        model_file: None,
        target_model_name: "CEMP_SCRATCH_PORTAL".to_string(),
        project_id: Some("PRJ-1".to_string()),
        revision: Some("1".to_string()),
        host: None,
        port: None,
    };

    let preview = preview_rfem_model_workflow(td.path(), &preview_params).expect("preview");
    let details = build_harness_preview_details(&preview);

    assert_eq!(details["status"], "PREVIEW_READY");
    assert_eq!(details["mutation_executed"], false);
    assert_eq!(details["target_model_name"], "CEMP_SCRATCH_PORTAL");
    assert_eq!(details["plan_hash"], preview.plan_hash);
    assert_eq!(details["validation_passed"], true);
    assert_eq!(details["entity_counts"]["nodes"], 4);
    assert_eq!(details["entity_counts"]["lines"], 3);
    assert_eq!(details["entity_counts"]["members"], 3);

    // Verify confirmation phrase format
    let expected_phrase = build_confirmation_phrase("CEMP_SCRATCH_PORTAL", &preview.plan_hash);
    assert_eq!(details["confirmation_phrase"], expected_phrase);

    // Verify NO signing keys or HMAC token signatures are leaked in preview details
    let serialized = details.to_string();
    assert!(!serialized.contains(&preview.approval_token.token_signature));
    assert!(!serialized.contains("secret"));
    assert!(!serialized.contains("token_signature"));
}

#[tokio::test]
async fn test_harness_plan_hash_deterministic_across_previews() {
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");

    let model1 = create_benchmark_portal_frame();
    let model2 = create_benchmark_portal_frame();

    let p1 = preview_rfem_model_workflow(
        td.path(),
        &RfemModelPreviewParams {
            model: Some(model1.into()),
            model_file: None,
            target_model_name: "CEMP_PORTAL".to_string(),
            project_id: Some("PRJ".to_string()),
            revision: Some("1".to_string()),
            host: None,
            port: None,
        },
    )
    .expect("p1");

    let p2 = preview_rfem_model_workflow(
        td.path(),
        &RfemModelPreviewParams {
            model: Some(model2.into()),
            model_file: None,
            target_model_name: "CEMP_PORTAL".to_string(),
            project_id: Some("PRJ".to_string()),
            revision: Some("1".to_string()),
            host: None,
            port: None,
        },
    )
    .expect("p2");

    assert_eq!(
        p1.plan_hash, p2.plan_hash,
        "Identical structural models must produce identical canonical plan hashes"
    );
    assert_eq!(
        p1.plan_hash.len(),
        64,
        "SHA-256 hash must be 64 hex characters"
    );
}

#[test]
fn test_harness_plan_hash_validation() {
    let hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    assert!(validate_harness_plan_hash(hash, hash).is_ok());
    assert!(validate_harness_plan_hash(&hash.to_uppercase(), hash).is_ok());
    assert!(validate_harness_plan_hash(&format!("  {}  ", hash), hash).is_ok());

    // Mismatches
    assert!(validate_harness_plan_hash("different_hash", hash).is_err());
    assert!(validate_harness_plan_hash("", hash).is_err());
    assert!(validate_harness_plan_hash("   ", hash).is_err());
}

#[test]
fn test_harness_confirmation_phrase_verification() {
    let name = "CEMP_SCRATCH_PORTAL";
    let hash = "abc123def4567890123456789012345678901234567890123456789012345678";
    let phrase = build_confirmation_phrase(name, hash);
    assert_eq!(phrase, "CREATE CEMP_SCRATCH_PORTAL abc123de");

    assert!(verify_confirmation_phrase(
        name,
        hash,
        "CREATE CEMP_SCRATCH_PORTAL abc123de"
    ));
    assert!(verify_confirmation_phrase(
        name,
        hash,
        "  CREATE CEMP_SCRATCH_PORTAL abc123de  \n"
    ));

    // Incorrect inputs
    assert!(!verify_confirmation_phrase(
        name,
        hash,
        "CREATE CEMP_SCRATCH_PORTAL abc123df"
    ));
    assert!(!verify_confirmation_phrase(
        name,
        hash,
        "CREATE OTHER_MODEL abc123de"
    ));
    assert!(!verify_confirmation_phrase(name, hash, "yes"));
    assert!(!verify_confirmation_phrase(name, hash, ""));
}

#[tokio::test]
async fn test_preview_only_never_consumes_approval_nonce() {
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");

    let model = create_benchmark_portal_frame();
    let preview = preview_rfem_model_workflow(
        td.path(),
        &RfemModelPreviewParams {
            model: Some(model.into()),
            model_file: None,
            target_model_name: "CEMP_PREVIEW_TEST".to_string(),
            project_id: Some("PRJ-PREVIEW".to_string()),
            revision: Some("1".to_string()),
            host: None,
            port: None,
        },
    )
    .expect("preview");

    // The nonce must NOT be in the ledger yet
    let ledger_path = td.path().join(".cemp").join("approval_ledger.json");
    if ledger_path.exists() {
        let content = std::fs::read_to_string(&ledger_path).expect("read");
        assert!(!content.contains(&preview.approval_token.nonce));
    }
}

#[test]
fn test_harness_classify_apply_outcome() {
    use std::collections::BTreeMap;
    let summary = create_benchmark_portal_frame().summary();

    // 1. Success with VERIFIED_MATCH -> 0
    let match_report = RfemModelApplyReport {
        status: "MUTATION_APPLIED".to_string(),
        execution_mode: "live".to_string(),
        target_model_name: "T".to_string(),
        rfem_model_id: Some("M-1".to_string()),
        project_id: "P".to_string(),
        revision: "1".to_string(),
        created_counts: BTreeMap::new(),
        warnings: vec![],
        core_requests_consumed: 7,
        service_requests_consumed: 0,
        core_requests_attempted: Some(7),
        core_requests_failed: Some(0),
        service_requests_attempted: Some(0),
        service_requests_failed: Some(0),
        dlubal_subscription_requests_before: None,
        dlubal_subscription_requests_after: None,
        dlubal_subscription_counter_delta: None,
        verification: RfemVerificationReport {
            status: "VERIFIED_MATCH".to_string(),
            plan_hash: "hash".to_string(),
            readback_hash: "hash".to_string(),
            discrepancies: vec![],
            tolerance_used: 1e-4,
        },
        summary: summary.clone(),
        extended_summary: None,
    };
    assert_eq!(
        classify_apply_outcome(&Ok(match_report)),
        ("VERIFIED_MATCH", 0)
    );

    // 2. Discrepancy detected -> 7
    let disc_err = RfemWorkflowError::VerificationFailed("discrepancies found".to_string());
    assert_eq!(
        classify_apply_outcome(&Err(disc_err)),
        ("DISCREPANCY_DETECTED", 7)
    );

    // 3. Partial failure / reconciliation required -> 8
    let recon_err = RfemWorkflowError::OperationFailed {
        code: "ERR_MODEL_MUTATE_PARTIAL_FAILURE".to_string(),
        message: "batch creation failed after model creation".to_string(),
    };
    assert_eq!(
        classify_apply_outcome(&Err(recon_err)),
        ("RECONCILIATION_REQUIRED", 8)
    );

    // 4. Other operation failure -> 1
    let op_err = RfemWorkflowError::OperationFailed {
        code: "ERR_UNKNOWN".to_string(),
        message: "something failed".to_string(),
    };
    assert_eq!(
        classify_apply_outcome(&Err(op_err)),
        ("OPERATION_FAILED", 1)
    );
}

#[test]
fn test_harness_cli_flags_and_deprecated_approval() {
    let harness_exe = env!("CARGO_BIN_EXE_cemp-rfem-harness");

    // 1. Missing mode exits 3
    let output_no_mode = std::process::Command::new(harness_exe)
        .output()
        .expect("exec");
    assert_eq!(output_no_mode.status.code(), Some(3));

    // 2. Conflicting modes exit 3
    let output_conflicting = std::process::Command::new(harness_exe)
        .args(["--preflight-only", "--preview-only"])
        .output()
        .expect("exec");
    assert_eq!(output_conflicting.status.code(), Some(3));

    // 3. Deprecated --approve-live-creation exits 3
    let output_deprecated = std::process::Command::new(harness_exe)
        .arg("--approve-live-creation")
        .output()
        .expect("exec");
    assert_eq!(output_deprecated.status.code(), Some(3));
    let stdout_str = String::from_utf8_lossy(&output_deprecated.stdout);
    assert!(stdout_str.contains("BLOCKED — DEPRECATED FLAG"));

    // 4. --preview-only without --target-model-name exits 3
    let output_preview_missing = std::process::Command::new(harness_exe)
        .arg("--preview-only")
        .output()
        .expect("exec");
    assert_eq!(output_preview_missing.status.code(), Some(3));

    // 5. --apply-live without --expected-plan-hash exits 3
    let output_apply_missing = std::process::Command::new(harness_exe)
        .args(["--apply-live", "--target-model-name", "TEST"])
        .output()
        .expect("exec");
    assert_eq!(output_apply_missing.status.code(), Some(3));
}

fn build_authorized_analysis_params(
    workspace: &std::path::Path,
    target_model_name: &str,
    expected_model_id: Option<&str>,
    port: u16,
    auth_ref: Option<&str>,
) -> RfemAnalysisRunParams {
    let preview = preview_rfem_analysis_workflow(
        workspace,
        &RfemAnalysisPreviewParams {
            host: Some("127.0.0.1".to_string()),
            port: Some(port),
            target_model_name: target_model_name.to_string(),
            expected_model_id: expected_model_id.map(ToString::to_string),
            calculate_all: true,
            loading_ids: Vec::new(),
            skip_warnings: true,
            project_id: Some("CEMP-M6-4-TEST".to_string()),
            revision: Some("1".to_string()),
        },
    )
    .expect("preview_rfem_analysis_workflow");

    RfemAnalysisRunParams {
        host: Some("127.0.0.1".to_string()),
        port: Some(port),
        target_model_name: Some(target_model_name.to_string()),
        expected_model_id: expected_model_id.map(ToString::to_string),
        project_id: Some("CEMP-M6-4-TEST".to_string()),
        revision: Some("1".to_string()),
        calculate_all: true,
        loading_ids: Vec::new(),
        skip_warnings: true,
        allow_active_model_fallback: false,
        approval_token: Some(preview.approval_token),
        approved: true,
        client_authorization_reference: auth_ref.map(ToString::to_string),
    }
}

#[tokio::test]
async fn test_analysis_run_requires_approval() {
    let temp = tempdir().unwrap();
    let params = RfemAnalysisRunParams {
        host: Some("127.0.0.1".to_string()),
        port: Some(9000),
        target_model_name: Some("TEST_MODEL".to_string()),
        approved: false,
        ..Default::default()
    };

    let result = run_rfem_analysis_workflow(temp.path(), &params).await;
    match result {
        Err(RfemWorkflowError::ApprovalRequired) => {}
        other => panic!("Expected ApprovalRequired, got: {other:?}"),
    }
}

#[tokio::test]
async fn test_analysis_run_rejects_approved_without_token() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    let temp = tempdir().unwrap();
    let params = RfemAnalysisRunParams {
        host: Some("127.0.0.1".to_string()),
        port: Some(9000),
        target_model_name: Some("TEST_MODEL".to_string()),
        approved: true,
        approval_token: None,
        ..Default::default()
    };

    let result = run_rfem_analysis_workflow(temp.path(), &params).await;
    match result {
        Err(RfemWorkflowError::InvalidApprovalToken(_)) => {}
        other => {
            panic!("Expected InvalidApprovalToken when approval_token is missing, got: {other:?}")
        }
    }
}

#[tokio::test]
async fn test_analysis_run_mock_success_and_lifecycle() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    std::env::set_var("CEMP_TEST_MOCK_SOLVER", "1");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_SINGULARITY");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_TIMEOUT");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_CONNECTION_LOST");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_RESULTS_UNAVAILABLE");

    let temp = tempdir().unwrap();
    let params = build_authorized_analysis_params(
        temp.path(),
        "TEST_M64_FRAME",
        Some("85b552ab-1309-424e-add8-3b5a71fe3be9"),
        9000,
        Some("test-session-123"),
    );

    let report = run_rfem_analysis_workflow(temp.path(), &params)
        .await
        .expect("run_rfem_analysis_workflow failed in mock mode");

    std::env::remove_var("CEMP_TEST_MOCK_SOLVER");

    assert_eq!(report.status, "COMPLETED");
    assert_eq!(report.lifecycle_state, SolverLifecycleState::Completed);
    assert_eq!(report.execution_mode, "mock");
    assert!(report.succeeded);
    assert!(report.has_results);
    assert!(
        report.is_fake_solver,
        "Mock solver must report is_fake_solver: true"
    );
    assert_eq!(report.core_requests_consumed, 1);
    assert_eq!(report.service_requests_consumed, 1);
    assert!(report.diagnostics.is_empty());
    assert!(!report.operation_id.is_empty());
    assert!(!report.correlation_id.is_empty());
    assert!(!report.analysis_plan_hash.is_empty());

    // Invariant: lifecycle progression NotStarted -> Preflight -> Submitted -> Running -> Completed
    let history = &report.lifecycle_history;
    assert!(history.len() >= 4);
    assert_eq!(history[0].from_state, SolverLifecycleState::NotStarted);
    assert_eq!(history[0].to_state, SolverLifecycleState::Preflight);
    assert_eq!(history[1].from_state, SolverLifecycleState::Preflight);
    assert_eq!(history[1].to_state, SolverLifecycleState::Submitted);
    assert_eq!(history[2].from_state, SolverLifecycleState::Submitted);
    assert_eq!(history[2].to_state, SolverLifecycleState::Running);
    assert_eq!(history[3].from_state, SolverLifecycleState::Running);
    assert_eq!(history[3].to_state, SolverLifecycleState::Completed);
}

#[tokio::test]
async fn test_analysis_run_mock_singularity_diagnostic() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    std::env::set_var("CEMP_TEST_MOCK_SOLVER", "1");
    std::env::set_var("CEMP_TEST_MOCK_SOLVER_SINGULARITY", "1");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_TIMEOUT");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_CONNECTION_LOST");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_RESULTS_UNAVAILABLE");

    let temp = tempdir().unwrap();
    let params = build_authorized_analysis_params(
        temp.path(),
        "TEST_M64_FRAME",
        None,
        9000,
        Some("test-singularity-456"),
    );

    let report = run_rfem_analysis_workflow(temp.path(), &params)
        .await
        .expect("run_rfem_analysis_workflow should return report on solver failure");

    std::env::remove_var("CEMP_TEST_MOCK_SOLVER");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_SINGULARITY");

    assert_eq!(report.status, "FAILED");
    assert_eq!(report.lifecycle_state, SolverLifecycleState::Failed);
    assert!(!report.succeeded);
    assert!(!report.has_results);
    assert!(
        report.is_fake_solver,
        "Mock solver must report is_fake_solver: true"
    );
    assert_eq!(report.diagnostics.len(), 1);
    let diag = &report.diagnostics[0];
    assert_eq!(diag.code, SolverDiagnosticCode::NumericalSingularity);
    assert_eq!(diag.severity, DiagnosticSeverity::Fatal);
    assert_eq!(diag.entity_type.as_deref(), Some("member"));
    assert_eq!(diag.entity_id, Some(3));
    assert_eq!(diag.dof_index, Some(5));

    // Invariant: lifecycle progression NotStarted -> Preflight -> Submitted -> Running -> Failed
    let history = &report.lifecycle_history;
    assert!(history.len() >= 4);
    assert_eq!(history[3].from_state, SolverLifecycleState::Running);
    assert_eq!(history[3].to_state, SolverLifecycleState::Failed);
}

#[tokio::test]
async fn test_analysis_run_mock_timeout_transition() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    std::env::set_var("CEMP_TEST_MOCK_SOLVER", "1");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_SINGULARITY");
    std::env::set_var("CEMP_TEST_MOCK_SOLVER_TIMEOUT", "1");
    std::env::set_var("CEMP_TEST_MOCK_RECONCILE_OUTCOME", "no_results");

    let temp = tempdir().unwrap();
    let params = build_authorized_analysis_params(
        temp.path(),
        "TEST_M64_FRAME",
        Some("85b552ab-1309-424e-add8-3b5a71fe3be9"),
        9000,
        Some("test-timeout-789"),
    );

    let report = run_rfem_analysis_workflow(temp.path(), &params)
        .await
        .expect("run_rfem_analysis_workflow should handle worker timeout and reconcile read-only");

    std::env::remove_var("CEMP_TEST_MOCK_SOLVER");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_TIMEOUT");
    std::env::remove_var("CEMP_TEST_MOCK_RECONCILE_OUTCOME");

    assert_eq!(report.status, "RECONCILIATION_REQUIRED");
    assert_eq!(
        report.lifecycle_state,
        SolverLifecycleState::ReconciliationRequired
    );
    assert!(report.lifecycle_state.requires_reconciliation());
    assert!(!report.succeeded);
    assert!(
        report.is_fake_solver,
        "Mock solver must report is_fake_solver: true"
    );
    assert!(
        report.reconciliation.is_some(),
        "Timeout must run read-only reconciliation without solver retry"
    );
    let recon = report.reconciliation.as_ref().unwrap();
    assert_eq!(recon.core_requests_attempted, 0);
    assert_eq!(recon.core_requests_consumed, 0);
    assert!(recon.reachable);
    assert_eq!(recon.has_results, Some(false));
    assert_eq!(
        recon.operation_id.as_deref(),
        Some(report.operation_id.as_str())
    );
    assert_eq!(
        recon.correlation_id.as_deref(),
        Some(report.correlation_id.as_str())
    );

    // Invariant: NotStarted -> Preflight -> Submitted -> Running -> TimedOut -> ReconciliationRequired
    let history = &report.lifecycle_history;
    assert_eq!(history.len(), 5);
    assert_eq!(history[3].from_state, SolverLifecycleState::Running);
    assert_eq!(history[3].to_state, SolverLifecycleState::TimedOut);
    assert_eq!(history[4].from_state, SolverLifecycleState::TimedOut);
    assert_eq!(
        history[4].to_state,
        SolverLifecycleState::ReconciliationRequired
    );
}

#[tokio::test]
async fn test_analysis_run_mock_results_unavailable() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    std::env::set_var("CEMP_TEST_MOCK_SOLVER", "1");
    std::env::set_var("CEMP_TEST_MOCK_SOLVER_RESULTS_UNAVAILABLE", "1");

    let temp = tempdir().unwrap();
    let params = build_authorized_analysis_params(
        temp.path(),
        "TEST_M64_FRAME",
        Some("85b552ab-1309-424e-add8-3b5a71fe3be9"),
        9000,
        Some("test-results-unavail"),
    );

    let report = run_rfem_analysis_workflow(temp.path(), &params)
        .await
        .expect("results_unavailable should return structured report");

    std::env::remove_var("CEMP_TEST_MOCK_SOLVER");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_RESULTS_UNAVAILABLE");

    assert_eq!(report.status, "RESULTS_UNAVAILABLE");
    assert_eq!(
        report.lifecycle_state,
        SolverLifecycleState::ResultsUnavailable
    );
    assert!(report.succeeded);
    assert!(!report.has_results);
    assert!(report
        .diagnostics
        .iter()
        .any(|d| d.code == SolverDiagnosticCode::ResultsNotAvailable));
}

#[tokio::test]
async fn test_analysis_run_mock_connection_loss_and_duplicate_guard() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    std::env::set_var("CEMP_TEST_MOCK_SOLVER", "1");
    std::env::set_var("CEMP_TEST_MOCK_SOLVER_CONNECTION_LOST", "1");
    std::env::set_var("CEMP_TEST_MOCK_RECONCILE_OUTCOME", "completed");

    let temp = tempdir().unwrap();
    let guid = "85b552ab-1309-424e-add8-3b5a71fe3be9";
    let params1 = build_authorized_analysis_params(
        temp.path(),
        "CEMP_SCRATCH_M63_20261112",
        Some(guid),
        9000,
        Some("conn-loss"),
    );

    let report1 = run_rfem_analysis_workflow(temp.path(), &params1)
        .await
        .expect("connection loss should produce reconciliation report");

    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_CONNECTION_LOST");

    assert_eq!(report1.status, "RECONCILIATION_REQUIRED");
    assert_eq!(
        report1.lifecycle_state,
        SolverLifecycleState::ReconciliationRequired
    );
    assert_eq!(report1.lifecycle_history.len(), 5);
    assert_eq!(
        report1.lifecycle_history[3].to_state,
        SolverLifecycleState::ConnectionLost
    );
    assert_eq!(
        report1.lifecycle_history[4].to_state,
        SolverLifecycleState::ReconciliationRequired
    );
    assert_eq!(
        report1.reconciliation.as_ref().unwrap().has_results,
        Some(true)
    );

    // Duplicate retry must be blocked fail-closed by AnalysisOperationLedger!
    let params2 = build_authorized_analysis_params(
        temp.path(),
        "CEMP_SCRATCH_M63_20261112",
        Some(guid),
        9000,
        Some("dup-retry"),
    );
    let dup_res = run_rfem_analysis_workflow(temp.path(), &params2).await;
    match dup_res {
        Err(RfemWorkflowError::OperationFailed { code, .. }) => {
            assert_eq!(code, "ERR_UNRESOLVED_ANALYSIS_OPERATION");
        }
        other => panic!("Expected ERR_UNRESOLVED_ANALYSIS_OPERATION block, got: {other:?}"),
    }

    // Standalone read-only reconciliation clears the guard when explicitly requested and verified
    let recon = reconcile_rfem_analysis_workflow(
        temp.path(),
        &RfemAnalysisReconcileParams {
            host: Some("127.0.0.1".to_string()),
            port: Some(9000),
            target_model_name: Some("CEMP_SCRATCH_M63_20261112".to_string()),
            expected_model_id: Some(guid.to_string()),
            has_results_before: Some(false),
            clear_unresolved_if_verified: true,
        },
    )
    .await
    .expect("reconcile_rfem_analysis_workflow");
    assert!(recon.unresolved_ledger_cleared);
    assert_eq!(recon.core_requests_consumed, 0);

    // Subsequent fresh authorized execution succeeds cleanly after clearance
    let params3 = build_authorized_analysis_params(
        temp.path(),
        "CEMP_SCRATCH_M63_20261112",
        Some(guid),
        9000,
        Some("post-clear"),
    );
    let report3 = run_rfem_analysis_workflow(temp.path(), &params3)
        .await
        .expect("run after reconciliation clearance should succeed");

    std::env::remove_var("CEMP_TEST_MOCK_SOLVER");
    std::env::remove_var("CEMP_TEST_MOCK_RECONCILE_OUTCOME");

    assert_eq!(report3.status, "COMPLETED");
    assert_eq!(report3.lifecycle_state, SolverLifecycleState::Completed);
}

#[tokio::test]
async fn test_analysis_run_live_failure_never_reports_fake_solver() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_TIMEOUT");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_SINGULARITY");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_CONNECTION_LOST");
    std::env::remove_var("CEMP_TEST_MOCK_SOLVER_RESULTS_UNAVAILABLE");

    let temp = tempdir().unwrap();
    // Closed loopback port guarantees no live RFEM gRPC call succeeds, exercising real live failure path
    let params = build_authorized_analysis_params(
        temp.path(),
        "CEMP_SCRATCH_M63_20261112",
        Some("85b552ab-1309-424e-add8-3b5a71fe3be9"),
        59999,
        Some("live-failure-truthfulness"),
    );

    if locate_rfem_python_exe().is_some() && locate_rfem_worker_script().is_some() {
        let report = run_rfem_analysis_workflow(temp.path(), &params)
            .await
            .expect("live preflight worker failure returns FAILED report");
        assert_eq!(report.status, "FAILED");
        assert_eq!(report.lifecycle_state, SolverLifecycleState::Failed);
        assert_eq!(report.execution_mode, "live");
        assert!(
            !report.is_fake_solver,
            "CRITICAL: live worker failures must NEVER report is_fake_solver: true!"
        );
        assert!(!report.succeeded);
    }
}

#[tokio::test]
async fn test_analysis_token_security_tamper_scope_replay_and_endpoint() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key_guard = TestKeyGuard::new();
    std::env::set_var("CEMP_TEST_MOCK_SOLVER", "1");

    let temp = tempdir().unwrap();
    let guid = "85b552ab-1309-424e-add8-3b5a71fe3be9";

    // Non-loopback host rejected everywhere before touching any worker or token
    let bad_preview = preview_rfem_analysis_workflow(
        temp.path(),
        &RfemAnalysisPreviewParams {
            host: Some("10.0.0.5".to_string()),
            port: Some(9000),
            target_model_name: "CEMP_SCRATCH_M63_20261112".to_string(),
            expected_model_id: Some(guid.to_string()),
            calculate_all: true,
            loading_ids: Vec::new(),
            skip_warnings: true,
            project_id: None,
            revision: None,
        },
    );
    assert!(matches!(
        bad_preview,
        Err(RfemWorkflowError::EndpointSecurity(_))
    ));

    let preview = preview_rfem_analysis_workflow(
        temp.path(),
        &RfemAnalysisPreviewParams {
            host: Some("127.0.0.1".to_string()),
            port: Some(9000),
            target_model_name: "CEMP_SCRATCH_M63_20261112".to_string(),
            expected_model_id: Some(guid.to_string()),
            calculate_all: true,
            loading_ids: Vec::new(),
            skip_warnings: true,
            project_id: Some("CEMP-M6-4".to_string()),
            revision: Some("1".to_string()),
        },
    )
    .expect("preview");

    // Verify nonce namespace isolation ("analysis-" prefix vs M6.3.2 model creation nonces)
    assert!(preview.approval_token.nonce.starts_with("analysis-"));

    // 1. Tampered signature fails closed
    let mut tampered = preview.approval_token.clone();
    tampered.token_signature = "00".repeat(32);
    let p_tamper = RfemAnalysisRunParams {
        host: Some("127.0.0.1".to_string()),
        port: Some(9000),
        target_model_name: Some("CEMP_SCRATCH_M63_20261112".to_string()),
        expected_model_id: Some(guid.to_string()),
        project_id: Some("CEMP-M6-4".to_string()),
        revision: Some("1".to_string()),
        calculate_all: true,
        loading_ids: Vec::new(),
        skip_warnings: true,
        allow_active_model_fallback: false,
        approval_token: Some(tampered),
        approved: true,
        client_authorization_reference: None,
    };
    assert!(matches!(
        run_rfem_analysis_workflow(temp.path(), &p_tamper).await,
        Err(RfemWorkflowError::InvalidApprovalToken(_))
    ));

    // 2. Scope mismatch (changing calculate_all / expected_model_id after preview) fails closed
    let p_scope = RfemAnalysisRunParams {
        host: Some("127.0.0.1".to_string()),
        port: Some(9000),
        target_model_name: Some("CEMP_SCRATCH_M63_20261112".to_string()),
        expected_model_id: Some("00000000-0000-0000-0000-000000000000".to_string()),
        project_id: Some("CEMP-M6-4".to_string()),
        revision: Some("1".to_string()),
        calculate_all: true,
        loading_ids: Vec::new(),
        skip_warnings: true,
        allow_active_model_fallback: false,
        approval_token: Some(preview.approval_token.clone()),
        approved: true,
        client_authorization_reference: None,
    };
    assert!(matches!(
        run_rfem_analysis_workflow(temp.path(), &p_scope).await,
        Err(RfemWorkflowError::InvalidApprovalToken(_))
    ));

    // 3. Valid token consumes nonce once; replay rejected fail-closed!
    let p_valid = RfemAnalysisRunParams {
        host: Some("127.0.0.1".to_string()),
        port: Some(9000),
        target_model_name: Some("CEMP_SCRATCH_M63_20261112".to_string()),
        expected_model_id: Some(guid.to_string()),
        project_id: Some("CEMP-M6-4".to_string()),
        revision: Some("1".to_string()),
        calculate_all: true,
        loading_ids: Vec::new(),
        skip_warnings: true,
        allow_active_model_fallback: false,
        approval_token: Some(preview.approval_token.clone()),
        approved: true,
        client_authorization_reference: Some("first-use".to_string()),
    };
    let preview_summary = build_harness_analysis_preview_details(&preview);
    assert_eq!(
        preview_summary["target_model_name"],
        "CEMP_SCRATCH_M63_20261112"
    );
    assert!(preview_summary["analyze_command"]
        .as_str()
        .unwrap()
        .contains("--analyze-live"));

    let ok_res = run_rfem_analysis_workflow(temp.path(), &p_valid)
        .await
        .expect("first valid analysis execution");
    assert_eq!(ok_res.status, "COMPLETED");
    let ok_wrapped = Ok(ok_res);
    assert_eq!(classify_analysis_outcome(&ok_wrapped), ("COMPLETED", 0));

    let replay_res = run_rfem_analysis_workflow(temp.path(), &p_valid).await;
    assert!(matches!(
        replay_res,
        Err(RfemWorkflowError::InvalidApprovalToken(_))
    ));

    std::env::remove_var("CEMP_TEST_MOCK_SOLVER");
}

#[test]
fn test_analysis_confirmation_phrase_and_harness_cli_gates() {
    let hash = compute_canonical_analysis_plan_hash(
        "CEMP_SCRATCH_M63_20261112",
        Some("85b552ab-1309-424e-add8-3b5a71fe3be9"),
        true,
        &[],
        true,
        "CEMP-M6-4",
        "1",
        "127.0.0.1:9000",
    )
    .expect("canonical hash");

    let phrase = build_analysis_confirmation_phrase(
        "CEMP_SCRATCH_M63_20261112",
        Some("85b552ab-1309-424e-add8-3b5a71fe3be9"),
        &hash,
    );
    assert_eq!(
        phrase,
        format!("ANALYZE CEMP_SCRATCH_M63_20261112 85b552ab {}", &hash[..8])
    );
    assert!(verify_analysis_confirmation_phrase(
        "CEMP_SCRATCH_M63_20261112",
        Some("85b552ab-1309-424e-add8-3b5a71fe3be9"),
        &hash,
        &format!("  {phrase}\n"),
    ));
    assert!(!verify_analysis_confirmation_phrase(
        "CEMP_SCRATCH_M63_20261112",
        Some("85b552ab-1309-424e-add8-3b5a71fe3be9"),
        &hash,
        "CREATE CEMP_SCRATCH_M63_20261112 bad",
    ));

    // Verify reconcile capability registered in rfem_capabilities
    let cap_ids: Vec<String> = rfem_capabilities().into_iter().map(|c| c.id).collect();
    assert!(cap_ids.contains(&CAP_RFEM_ANALYSIS_RECONCILE.to_string()));

    let blocked_err: Result<cemp_mcp::workflows::rfem::RfemAnalysisRunReport, RfemWorkflowError> =
        Err(RfemWorkflowError::OperationFailed {
            code: "ERR_UNRESOLVED_ANALYSIS_OPERATION".to_string(),
            message: "pending".to_string(),
        });
    assert_eq!(
        classify_analysis_outcome(&blocked_err),
        ("RECONCILIATION_REQUIRED", 8)
    );

    // Verify harness binary rejects incomplete --preview-analysis / --analyze-live / --reconcile-analysis flags
    let bin = env!("CARGO_BIN_EXE_cemp-rfem-harness");

    let out_prev = std::process::Command::new(bin)
        .arg("--preview-analysis")
        .output()
        .expect("exec");
    assert_eq!(out_prev.status.code(), Some(3));

    let out_analyze_missing_guid = std::process::Command::new(bin)
        .args([
            "--analyze-live",
            "--target-model-name",
            "CEMP_SCRATCH_M63_20261112",
        ])
        .output()
        .expect("exec");
    assert_eq!(out_analyze_missing_guid.status.code(), Some(3));

    let out_analyze_missing_hash = std::process::Command::new(bin)
        .args([
            "--analyze-live",
            "--target-model-name",
            "CEMP_SCRATCH_M63_20261112",
            "--expected-model-id",
            "85b552ab-1309-424e-add8-3b5a71fe3be9",
        ])
        .output()
        .expect("exec");
    assert_eq!(out_analyze_missing_hash.status.code(), Some(3));

    let out_reconcile_missing = std::process::Command::new(bin)
        .arg("--reconcile-analysis")
        .output()
        .expect("exec");
    assert_eq!(out_reconcile_missing.status.code(), Some(3));
}

#[tokio::test]
async fn test_m65_results_preview_and_approval_token_contracts() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");

    let params = RfemResultsPreviewParams {
        host: None,
        port: None,
        target_model_name: "CEMP_SCRATCH_M63_20261112".to_string(),
        expected_model_id: Some("4F97CA73-98B6-409E-A469-AE86570B3868".to_string()),
        loading_filter: Some(vec![
            " CO1 ".to_string(),
            "LC1".to_string(),
            "CO1".to_string(),
        ]),
        output_path: Some("results/m65_test_bundle.json".to_string()),
        include_surface_results: false,
        include_dynamic: false,
        display_length_unit: Some(EngineeringUnit::Mm),
        display_angle_unit: Some(EngineeringUnit::Mrad),
        display_force_unit: Some(EngineeringUnit::KN),
        display_moment_unit: Some(EngineeringUnit::KNm),
        project_id: Some("CEMP-M6-5".to_string()),
        revision: Some("1".to_string()),
    };

    let preview = preview_rfem_results_workflow(td.path(), &params).expect("preview results");
    assert_eq!(preview.status, "RESULTS_PREVIEW_READY");
    assert_eq!(
        preview.expected_model_id.as_deref(),
        Some("4f97ca73-98b6-409e-a469-ae86570b3868")
    );
    assert_eq!(
        preview.loading_filter,
        vec!["CO1".to_string(), "LC1".to_string()]
    );
    assert_eq!(preview.estimated_core_requests, 3);
    assert!(preview.approval_token.nonce.starts_with("results-"));

    // Preview plan hash is deterministic for the exact canonical input
    let preview2 = preview_rfem_results_workflow(td.path(), &params).expect("preview2");
    assert_eq!(preview.results_plan_hash, preview2.results_plan_hash);
    assert_ne!(preview.approval_token.nonce, preview2.approval_token.nonce);

    // Confirmation phrase helper
    let phrase = build_results_confirmation_phrase(
        "CEMP_SCRATCH_M63_20261112",
        preview.expected_model_id.as_deref(),
        &preview.results_plan_hash,
    );
    assert!(phrase.starts_with("EXTRACT CEMP_SCRATCH_M63_20261112 4f97ca73 "));
    assert!(verify_results_confirmation_phrase(
        "CEMP_SCRATCH_M63_20261112",
        preview.expected_model_id.as_deref(),
        &preview.results_plan_hash,
        &format!("  {phrase}\n"),
    ));
    assert!(!verify_results_confirmation_phrase(
        "CEMP_SCRATCH_M63_20261112",
        preview.expected_model_id.as_deref(),
        &preview.results_plan_hash,
        "ANALYZE CEMP_SCRATCH_M63_20261112 4f97ca73 wrong",
    ));

    // Harness preview details helper includes extract_command and confirmation_phrase
    let details = build_harness_results_preview_details(&preview, None);
    assert_eq!(details["results_plan_hash"], preview.results_plan_hash);
    assert!(details["extract_command"]
        .as_str()
        .unwrap()
        .contains("--extract-results-live"));

    // Cross-domain nonce rejection (apply-/analyze- nonces must not verify as RfemResultsApprovalToken)
    let mut bad_domain_token = preview.approval_token.clone();
    bad_domain_token.nonce = "apply-1234".to_string();
    assert!(bad_domain_token
        .verify(
            &preview.results_plan_hash,
            "CEMP_SCRATCH_M63_20261112",
            preview.expected_model_id.as_deref(),
            &preview.loading_filter,
            &preview.output_path,
            "CEMP-M6-5",
            "1",
            "127.0.0.1:9000",
        )
        .is_err());

    // Tampered plan hash rejected
    let mut tampered_token = preview.approval_token.clone();
    tampered_token.results_plan_hash = "0".repeat(64);
    assert!(tampered_token
        .verify(
            &preview.results_plan_hash,
            "CEMP_SCRATCH_M63_20261112",
            preview.expected_model_id.as_deref(),
            &preview.loading_filter,
            &preview.output_path,
            "CEMP-M6-5",
            "1",
            "127.0.0.1:9000",
        )
        .is_err());

    // Path traversal rejected
    let mut bad_path = params.clone();
    bad_path.output_path = Some("../escape.json".to_string());
    assert!(preview_rfem_results_workflow(td.path(), &bad_path).is_err());

    // Incompatible display unit rejected (Force unit passed for length)
    let mut bad_unit = params.clone();
    bad_unit.display_length_unit = Some(EngineeringUnit::KN);
    assert!(preview_rfem_results_workflow(td.path(), &bad_unit).is_err());

    // Approved=false rejected in extract_rfem_results_workflow
    let mut unapproved = RfemResultsExtractParams {
        host: None,
        port: None,
        target_model_name: "CEMP_SCRATCH_M63_20261112".to_string(),
        expected_model_id: preview.expected_model_id.clone(),
        loading_filter: Some(vec!["CO1".to_string(), "LC1".to_string()]),
        include_surface_results: false,
        output_path: Some(preview.output_path.clone()),
        display_length_unit: Some(EngineeringUnit::Mm),
        display_angle_unit: Some(EngineeringUnit::Mrad),
        display_force_unit: Some(EngineeringUnit::KN),
        display_moment_unit: Some(EngineeringUnit::KNm),
        project_id: Some("CEMP-M6-5".to_string()),
        revision: Some("1".to_string()),
        approved: false,
        approval_token: preview.approval_token.clone(),
    };
    assert!(extract_rfem_results_workflow(td.path(), &unapproved)
        .await
        .is_err());
    unapproved.approved = true;

    // Nonce single-use enforcement via ApprovalLedger
    ApprovalLedger::consume_nonce(Some(td.path()), &preview.approval_token.nonce).expect("consume");
    assert!(ApprovalLedger::consume_nonce(Some(td.path()), &preview.approval_token.nonce).is_err());

    // Direct compute_canonical_results_plan_hash consistency check
    let recomputed = compute_canonical_results_plan_hash(
        "CEMP_SCRATCH_M63_20261112",
        preview.expected_model_id.as_deref(),
        &preview.loading_filter,
        &preview.output_path,
        EngineeringUnit::Mm,
        EngineeringUnit::Mrad,
        EngineeringUnit::KN,
        EngineeringUnit::KNm,
        "CEMP-M6-5",
        "1",
        "127.0.0.1:9000",
    )
    .expect("recomputed");
    assert_eq!(recomputed, preview.results_plan_hash);
}

#[test]
fn test_m65_persist_and_verify_result_bundle_disk_readback() {
    let td = tempdir().expect("tempdir");
    let result_set = StructuralResultSet {
        schema_version: STRUCTURAL_RESULTS_SCHEMA_VERSION.to_string(),
        source: StructuralResultSource {
            application: "rfem6".to_string(),
            application_version: Some("6.16.0006.370".to_string()),
            api_version: Some("2.16.6.370".to_string()),
            model_name: "CEMP_SCRATCH_M63_20261112".to_string(),
            model_id: Some("4f97ca73-98b6-409e-a469-ae86570b3868".to_string()),
            extraction_timestamp_utc: Some("2026-11-12T22:00:00Z".to_string()),
        },
        nodal_displacements: vec![StructuralNodalDisplacement {
            loading: "CO1".to_string(),
            node_id: 2,
            u_x: Length::meters(0.015),
            u_y: Length::meters(0.0),
            u_z: Length::meters(-0.002),
            phi_x: Angle::radians(0.0),
            phi_y: Angle::radians(0.004),
            phi_z: Angle::radians(0.0),
            coordinate_system: "global_xyz".to_string(),
            tag: None,
        }],
        support_reactions: vec![StructuralSupportReaction {
            loading: "CO1".to_string(),
            node_id: 1,
            r_x: Force::newtons(-7500.0),
            r_y: Force::newtons(0.0),
            r_z: Force::newtons(61200.0),
            m_x: Moment::newton_meters(0.0),
            m_y: Moment::newton_meters(12000.0),
            m_z: Moment::newton_meters(0.0),
            coordinate_system: "global_xyz".to_string(),
            tag: None,
        }],
        member_internal_forces: vec![
            StructuralMemberInternalForce {
                loading: "CO1".to_string(),
                member_id: 1,
                station_index: 0,
                location_x: Length::meters(0.0),
                n: Force::newtons(-61200.0),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(7500.0),
                m_t: None,
                m_y: Moment::newton_meters(-12000.0),
                m_z: Moment::newton_meters(0.0),
                axes_system: "member_local_xyz".to_string(),
                tag: None,
            },
            StructuralMemberInternalForce {
                loading: "CO1".to_string(),
                member_id: 1,
                station_index: 1,
                location_x: Length::meters(3.0),
                n: Force::newtons(-59000.0),
                v_y: Force::newtons(0.0),
                v_z: Force::newtons(7500.0),
                m_t: Some(Moment::newton_meters(0.0)),
                m_y: Moment::newton_meters(10500.0),
                m_z: Moment::newton_meters(0.0),
                axes_system: "member_local_xyz".to_string(),
                tag: None,
            },
        ],
        surface_internal_forces: Vec::new(),
        loading_catalog: Vec::new(),
        unit_metadata: Default::default(),
        warnings: Vec::new(),
    };

    result_set.validate().expect("validate");
    let tables = result_set
        .to_si_engineering_tables(Some("CEMP-M6-5"), Some(1))
        .expect("tables");
    let summary = result_set.summary();
    let bundle = StructuralResultBundle {
        schema_version: STRUCTURAL_RESULT_BUNDLE_SCHEMA_VERSION.to_string(),
        project_id: Some("CEMP-M6-5".to_string()),
        project_revision: Some(1),
        result_set,
        summary,
        tables,
    };

    let persisted = persist_and_verify_result_bundle(
        td.path(),
        "results/CEMP_SCRATCH_M63_20261112/bundle.json",
        &bundle,
    )
    .expect("persist bundle");
    assert!(persisted.readback_verified);
    assert!(!persisted.manifest_registered);
    assert_eq!(persisted.file_sha256, persisted.readback_sha256);

    // When manifest.json exists in workspace, persist_and_verify_result_bundle registers MetadataJson
    let empty_manifest = cemp_project::ArtifactManifest::new("CEMP-M6-5", 1);
    std::fs::write(
        td.path().join("manifest.json"),
        serde_json::to_vec_pretty(&empty_manifest).expect("manifest json"),
    )
    .expect("write manifest.json");
    let persisted_with_manifest = persist_and_verify_result_bundle(
        td.path(),
        "results/CEMP_SCRATCH_M63_20261112/bundle.json",
        &bundle,
    )
    .expect("persist bundle with manifest");
    assert!(persisted_with_manifest.readback_verified);
    assert!(persisted_with_manifest.manifest_registered);
    let updated_manifest: cemp_project::ArtifactManifest = serde_json::from_str(
        &std::fs::read_to_string(td.path().join("manifest.json")).expect("read manifest.json"),
    )
    .expect("parse manifest.json");
    assert!(updated_manifest
        .artifacts
        .iter()
        .any(|a| a.path == persisted_with_manifest.relative_path));

    // Direct disk readback verification passes
    let verified = verify_persisted_result_bundle_on_disk(
        td.path(),
        &persisted.relative_path,
        &persisted.file_sha256,
        &persisted.canonical_bundle_sha256,
    )
    .expect("verify on disk");
    assert!(verified.readback_verified);

    // Tampered SHA-256 or file contents are detected
    assert!(verify_persisted_result_bundle_on_disk(
        td.path(),
        &persisted.relative_path,
        &"a".repeat(64),
        &persisted.canonical_bundle_sha256,
    )
    .is_err());

    let disk_path = td.path().join(&persisted.relative_path);
    std::fs::write(&disk_path, b"{\"corrupted\": true}").expect("corrupt");
    assert!(verify_persisted_result_bundle_on_disk(
        td.path(),
        &persisted.relative_path,
        &persisted.file_sha256,
        &persisted.canonical_bundle_sha256,
    )
    .is_err());
}

#[tokio::test]
async fn test_m65_mock_results_extract_workflow_end_to_end() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");

    std::fs::write(
        td.path().join("manifest.json"),
        serde_json::to_vec_pretty(&cemp_project::ArtifactManifest::new("CEMP-M6-5", 1))
            .expect("manifest json"),
    )
    .expect("write manifest.json");

    std::env::set_var("CEMP_TEST_MOCK_SOLVER", "1");

    // 1. Read-only worker results preview observation (0 Core quota)
    let obs = observe_rfem_results_preview_workflow(
        td.path(),
        None,
        None,
        "CEMP_SCRATCH_M63_20261112",
        Some("4f97ca73-98b6-409e-a469-ae86570b3868"),
        None,
    )
    .await;

    let preview_res = preview_rfem_results_workflow(
        td.path(),
        &RfemResultsPreviewParams {
            host: None,
            port: None,
            target_model_name: "CEMP_SCRATCH_M63_20261112".to_string(),
            expected_model_id: Some("4f97ca73-98b6-409e-a469-ae86570b3868".to_string()),
            loading_filter: None,
            output_path: Some("artifacts/m65_mock_results.json".to_string()),
            include_surface_results: false,
            include_dynamic: false,
            display_length_unit: Some(EngineeringUnit::Mm),
            display_angle_unit: Some(EngineeringUnit::Mrad),
            display_force_unit: Some(EngineeringUnit::KN),
            display_moment_unit: Some(EngineeringUnit::KNm),
            project_id: Some("CEMP-M6-5".to_string()),
            revision: Some("1".to_string()),
        },
    );

    let report_res = match &preview_res {
        Ok(preview) => {
            extract_rfem_results_workflow(
                td.path(),
                &RfemResultsExtractParams {
                    host: None,
                    port: None,
                    target_model_name: "CEMP_SCRATCH_M63_20261112".to_string(),
                    expected_model_id: Some("4f97ca73-98b6-409e-a469-ae86570b3868".to_string()),
                    loading_filter: None,
                    include_surface_results: false,
                    output_path: Some(preview.output_path.clone()),
                    display_length_unit: Some(EngineeringUnit::Mm),
                    display_angle_unit: Some(EngineeringUnit::Mrad),
                    display_force_unit: Some(EngineeringUnit::KN),
                    display_moment_unit: Some(EngineeringUnit::KNm),
                    project_id: Some("CEMP-M6-5".to_string()),
                    revision: Some("1".to_string()),
                    approved: true,
                    approval_token: preview.approval_token.clone(),
                },
            )
            .await
        }
        Err(_) => Err(RfemWorkflowError::ModelValidation("preview failed".into())),
    };

    // Attempt replay with the exact same preview token -> MUST be rejected (single-use nonce)
    let replay_res = match &preview_res {
        Ok(preview) => Some(
            extract_rfem_results_workflow(
                td.path(),
                &RfemResultsExtractParams {
                    host: None,
                    port: None,
                    target_model_name: "CEMP_SCRATCH_M63_20261112".to_string(),
                    expected_model_id: Some("4f97ca73-98b6-409e-a469-ae86570b3868".to_string()),
                    loading_filter: None,
                    include_surface_results: false,
                    output_path: Some(preview.output_path.clone()),
                    display_length_unit: Some(EngineeringUnit::Mm),
                    display_angle_unit: Some(EngineeringUnit::Mrad),
                    display_force_unit: Some(EngineeringUnit::KN),
                    display_moment_unit: Some(EngineeringUnit::KNm),
                    project_id: Some("CEMP-M6-5".to_string()),
                    revision: Some("1".to_string()),
                    approved: true,
                    approval_token: preview.approval_token.clone(),
                },
            )
            .await,
        ),
        Err(_) => None,
    };

    std::env::remove_var("CEMP_TEST_MOCK_SOLVER");

    let obs_val = obs.expect("mock observe preview");
    assert_eq!(obs_val["core_requests_consumed"].as_u64(), Some(0));
    assert_eq!(obs_val["has_results"].as_bool(), Some(true));
    assert_eq!(obs_val["is_fake_solver"].as_bool(), Some(true));

    let report = report_res.expect("mock extract report");
    assert_eq!(report.status, "RESULTS_EXTRACTED_VERIFIED");
    assert_eq!(report.verification_level, "WorkflowVerified");
    assert_eq!(report.execution_mode, "mock");
    assert!(report.is_fake_solver);
    assert!(report.readback_verified);
    assert!(report.manifest_registered);
    assert_eq!(report.core_requests_consumed, 3);
    assert!(!report.bundle.result_set.nodal_displacements.is_empty());
    assert!(!report.bundle.result_set.support_reactions.is_empty());
    assert!(!report.bundle.result_set.member_internal_forces.is_empty());
    assert_eq!(
        report.bundle.tables.nodal_displacements.definition.columns[3].data_type,
        cemp_units::TableDataType::Quantity(EngineeringUnit::Mm)
    );
    assert_eq!(
        report.bundle.tables.support_reactions.definition.columns[3].data_type,
        cemp_units::TableDataType::Quantity(EngineeringUnit::KN)
    );
    let my_col = report
        .bundle
        .tables
        .member_internal_forces
        .definition
        .columns
        .iter()
        .find(|c| c.id == "m_y")
        .expect("m_y column");
    assert_eq!(
        my_col.data_type,
        cemp_units::TableDataType::Quantity(EngineeringUnit::KNm)
    );

    assert!(replay_res.expect("replay result").is_err());
}

#[test]
fn test_m65_harness_results_cli_validation() {
    let bin = env!("CARGO_BIN_EXE_cemp-rfem-harness");

    let out_prev_missing = std::process::Command::new(bin)
        .arg("--preview-results")
        .output()
        .expect("exec");
    assert_eq!(out_prev_missing.status.code(), Some(3));

    let out_extract_missing_guid = std::process::Command::new(bin)
        .args([
            "--extract-results-live",
            "--target-model-name",
            "CEMP_SCRATCH_M63_20261112",
        ])
        .output()
        .expect("exec");
    assert_eq!(out_extract_missing_guid.status.code(), Some(3));

    let out_extract_missing_hash = std::process::Command::new(bin)
        .args([
            "--extract-results-live",
            "--target-model-name",
            "CEMP_SCRATCH_M63_20261112",
            "--expected-model-id",
            "4f97ca73-98b6-409e-a469-ae86570b3868",
        ])
        .output()
        .expect("exec");
    assert_eq!(out_extract_missing_hash.status.code(), Some(3));

    let out_conflict = std::process::Command::new(bin)
        .args([
            "--preview-results",
            "--analyze-live",
            "--target-model-name",
            "CEMP_SCRATCH_M63_20261112",
        ])
        .output()
        .expect("exec");
    assert_eq!(out_conflict.status.code(), Some(3));
}

#[tokio::test]
async fn test_core002_cemp_server_persists_worker_runtime_and_audit_log_across_calls() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let td = tempdir().expect("tempdir");

    let server = cemp_mcp::CempServer::new(td.path().to_path_buf());

    // Initially empty (lazy initialization on first use)
    let init_len = server
        .rfem_runtime
        .inspect(|opt| opt.map(|rt| rt.operation_ledger_len()))
        .await;
    assert_eq!(init_len, None);

    // Call 1: health
    let r1 = cemp_mcp::workflows::rfem::get_rfem_health_workflow_with_slot(
        &server.workspace,
        &server.rfem_runtime,
        &RfemHealthParams::default(),
    )
    .await;
    assert!(r1.is_ok(), "call 1 failed: {r1:?}");

    let (ledger_1, audit_1, state_1) = server
        .rfem_runtime
        .inspect(|opt| {
            let rt = opt.expect("persistent runtime initialized after call 1");
            (
                rt.operation_ledger_len(),
                rt.audit_log().snapshot().len(),
                rt.worker_state(RFEM_WORKER_ID).ok(),
            )
        })
        .await;
    assert_eq!(ledger_1, 1);
    assert!(
        audit_1 >= 3,
        "expected startup+operation audit events, got {audit_1}"
    );
    assert_eq!(
        state_1,
        Some(cemp_mcp::workers::runtime::WorkerLifecycleState::Ready)
    );

    // Call 2: health again reuses same Ready worker and accumulates operation_ledger & audit_log
    let r2 = cemp_mcp::workflows::rfem::get_rfem_health_workflow_with_slot(
        &server.workspace,
        &server.rfem_runtime,
        &RfemHealthParams::default(),
    )
    .await;
    assert!(r2.is_ok(), "call 2 failed: {r2:?}");

    let (ledger_2, audit_2) = server
        .rfem_runtime
        .inspect(|opt| {
            let rt = opt.expect("persistent runtime present after call 2");
            (rt.operation_ledger_len(), rt.audit_log().snapshot().len())
        })
        .await;
    assert_eq!(ledger_2, 2);
    assert!(
        audit_2 > audit_1,
        "audit log must accumulate across calls: {audit_2} <= {audit_1}"
    );

    // Explicit clean shutdown drains slot cleanly
    server.shutdown_workers("test complete").await;
    let after_shutdown = server.rfem_runtime.inspect(|opt| opt.is_some()).await;
    assert!(!after_shutdown);
}

struct ScopedEnvVar {
    key: &'static str,
    prev: Option<std::ffi::OsString>,
}

impl ScopedEnvVar {
    fn set(key: &'static str, value: &std::ffi::OsStr) -> Self {
        let prev = std::env::var_os(key);
        std::env::set_var(key, value);
        Self { key, prev }
    }

    fn unset(key: &'static str) -> Self {
        let prev = std::env::var_os(key);
        std::env::remove_var(key);
        Self { key, prev }
    }
}

impl Drop for ScopedEnvVar {
    fn drop(&mut self) {
        if let Some(ref old) = self.prev {
            std::env::set_var(self.key, old);
        } else {
            std::env::remove_var(self.key);
        }
    }
}

#[tokio::test]
async fn test_rfem003_rejects_path_traversal_shell_wrapper_and_windowsapps_overrides() {
    let _lock = ENV_LOCK.lock().await;
    let temp = tempdir().unwrap();

    // 1. Shell wrapper (.bat / .sh) rejected
    let bat_path = temp.path().join("fake_python.bat");
    std::fs::write(&bat_path, b"@echo off\r\n").unwrap();
    {
        let _env = ScopedEnvVar::set("CEMP_RFEM_PYTHON_EXE", bat_path.as_os_str());
        assert_eq!(locate_rfem_python_exe(), None);
    }

    // 2. Path traversal ('..') rejected
    let traversal_path = temp.path().join("..").join("python.exe");
    {
        let _env = ScopedEnvVar::set("CEMP_RFEM_PYTHON_EXE", traversal_path.as_os_str());
        assert_eq!(locate_rfem_python_exe(), None);
    }

    // 3. Windows Store WindowsApps execution alias rejected
    let winapps_dir = temp.path().join("WindowsApps");
    std::fs::create_dir_all(&winapps_dir).unwrap();
    let alias_path = winapps_dir.join("python.exe");
    std::fs::write(&alias_path, b"stub").unwrap();
    {
        let _env = ScopedEnvVar::set("CEMP_RFEM_PYTHON_EXE", alias_path.as_os_str());
        assert_eq!(locate_rfem_python_exe(), None);
    }
}

#[tokio::test]
async fn test_rfem003_no_unscoped_path_fallback_when_vendor_and_override_absent() {
    let _lock = ENV_LOCK.lock().await;
    let temp = tempdir().unwrap();
    let decoy_bin = temp.path().join("unscoped_path_bin");
    std::fs::create_dir_all(&decoy_bin).unwrap();
    let decoy_py = decoy_bin.join("python.exe");
    let decoy_py_unix = decoy_bin.join("python3");
    std::fs::write(&decoy_py, b"decoy").unwrap();
    std::fs::write(&decoy_py_unix, b"decoy").unwrap();

    let _unset_override = ScopedEnvVar::unset("CEMP_RFEM_PYTHON_EXE");
    let prev_path = std::env::var_os("PATH").unwrap_or_default();
    let sep = if cfg!(windows) { ";" } else { ":" };
    let new_path = format!(
        "{}{}{}",
        decoy_bin.display(),
        sep,
        prev_path.to_string_lossy()
    );
    let _path_guard = ScopedEnvVar::set("PATH", std::ffi::OsStr::new(&new_path));

    let found = locate_rfem_python_exe();
    assert_ne!(found.as_deref(), Some(decoy_py.as_path()));
    assert_ne!(found.as_deref(), Some(decoy_py_unix.as_path()));
    if let Some(ref resolved) = found {
        assert!(
            !resolved.starts_with(&decoy_bin),
            "locate_rfem_python_exe must never fall back to unscoped PATH directory: {}",
            resolved.display()
        );
    }
}

#[tokio::test]
async fn test_rfem003_discover_rfem_python_runtime_gates_vendor_flag_and_accepts_explicit() {
    use cemp_mcp::workers::rfem::discover_rfem_python_runtime;

    let _lock = ENV_LOCK.lock().await;
    let _unset_override = ScopedEnvVar::unset("CEMP_RFEM_PYTHON_EXE");
    let decoy_root = tempdir().unwrap();

    // When allow_vendor_runtime = false and no explicit override is provided, vendor discovery stays disabled.
    let disabled_info =
        discover_rfem_python_runtime(false, None, Some(decoy_root.path().to_path_buf())).await;
    assert!(
        disabled_info.selected_interpreter.is_none(),
        "vendor discovery must stay disabled when allow_vendor_runtime=false and no override is set"
    );

    // When an explicit real Python interpreter is provided (and worker_root is real), M8 discovery validates & accepts it.
    if let Some(real_py) = mock_test_python_exe() {
        let accepted = discover_rfem_python_runtime(false, Some(real_py.clone()), None).await;
        assert!(
            accepted.available,
            "explicit valid Python interpreter should pass M8 discovery: {:?}",
            accepted.discovery_diagnostics
        );
        assert!(accepted.selected_interpreter.is_some());
    }
}

#[tokio::test]
async fn test_rfem003_worker_spec_enforces_isolated_mode_flag_and_rejects_symlink_script_escape() {
    let _lock = ENV_LOCK.lock().await;
    let temp = tempdir().unwrap();

    // 1. Spec always launches Python in isolated mode (-I) before unbuffered (-u)
    let py = temp.path().join("python.exe");
    let script = temp.path().join("cemp_rfem_worker.py");
    std::fs::write(&py, b"py").unwrap();
    std::fs::write(&script, b"print('ok')").unwrap();
    let spec = build_rfem_worker_spec(&py, &script, temp.path());
    assert_eq!(spec.fixed_args.first().map(String::as_str), Some("-I"));
    assert_eq!(spec.fixed_args.get(1).map(String::as_str), Some("-u"));

    // 2. Traversal path in CEMP_RFEM_WORKER_SCRIPT is rejected
    let traversal = temp.path().join("..").join("cemp_rfem_worker.py");
    {
        let _env = ScopedEnvVar::set("CEMP_RFEM_WORKER_SCRIPT", traversal.as_os_str());
        assert_eq!(locate_rfem_worker_script(), None);
    }

    // 3. Symlink override is rejected
    let link_path = temp.path().join("symlinked_worker.py");
    let created_link = {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&script, &link_path).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(&script, &link_path).is_ok()
        }
    };
    if created_link {
        let _env = ScopedEnvVar::set("CEMP_RFEM_WORKER_SCRIPT", link_path.as_os_str());
        assert_eq!(locate_rfem_worker_script(), None);
    }
}

#[tokio::test]
async fn test_h5_extended_model_preview_apply_and_model_file_ipc_offload() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let _mock = ScopedEnvVar::set("CEMP_TEST_MOCK_MODEL_CREATE", std::ffi::OsStr::new("1"));
    let td = tempdir().expect("tempdir");

    let mut base = create_valid_test_portal_frame();
    // Add an accelerogram with enough samples (~15k) so the JSON exceeds 1 MiB and triggers H2 file-ref offload
    let samples: Vec<cemp_structural::AccelerationSample> = (0..15_000)
        .map(|i| cemp_structural::AccelerationSample {
            time: cemp_units::Time::seconds(i as f64 * 0.005),
            acceleration: cemp_units::Acceleration::meters_per_second_squared(
                (i as f64 * 0.05).sin() * 2.5,
            ),
        })
        .collect();
    let ext = ExtendedStructuralModel {
        base: {
            base.nodes.push(StructuralNode {
                id: 5,
                x: Length::meters(0.0),
                y: Length::meters(4.0),
                z: Length::meters(3.5),
                support_id: None,
                comment: None,
            });
            base.nodes.push(StructuralNode {
                id: 6,
                x: Length::meters(5.0),
                y: Length::meters(4.0),
                z: Length::meters(3.5),
                support_id: None,
                comment: None,
            });
            base
        },
        orthotropic_materials: vec![],
        diaphragm_groups: vec![],
        link_properties: vec![],
        links: vec![],
        surface_thicknesses: vec![StructuralSurfaceThickness {
            id: 1,
            name: "Slab 200mm".to_string(),
            material: MaterialReference::Isotropic(1),
            thickness: Length::meters(0.20),
            orthotropic_rotation_rad: Angle::radians(0.0),
            provenance: None,
            comment: None,
        }],
        surfaces: vec![StructuralSurface {
            id: 1,
            name: "Slab 1".to_string(),
            surface_type: SurfaceStiffnessType::Standard,
            classification: StructuralSurfaceClassification::RoofSlab,
            thickness_id: 1,
            boundary_node_ids: vec![2, 3, 6, 5],
            boundary_line_ids: vec![],
            openings: vec![],
            local_axes: StructuralSurfaceLocalAxes::default(),
            diaphragm_rigid_in_plane: false,
            planarity_tolerance_m: Length::millimeters(1.0).to(),
            comment: None,
        }],
        line_supports: vec![],
        semi_rigid_joints: vec![],
        nodal_masses: vec![],
        nodal_mass_includes_elements: false,
        rigid_body_node_groups: vec![],
        load_to_mass_conversions: vec![],
        damping_definitions: vec![],
        modal_analysis_settings: vec![],
        accelerograms: vec![cemp_structural::AccelerationTimeHistory {
            id: 1,
            name: "H5_Large_Measured_Record".to_string(),
            source_unit: cemp_structural::AccelerationUnitTag::MetersPerSecondSquared,
            samples,
            source_reference: Some("Station A".to_string()),
            source_kind: cemp_structural::AccelerogramSourceKind::Measured,
            provenance: cemp_structural::InputProvenanceStatus::Measured,
            comment: None,
        }],
        time_history_analysis_settings: vec![],
        time_history_cases: vec![],
        surface_loads: vec![cemp_structural::StructuralSurfaceLoad {
            id: 1,
            load_case_id: 1,
            surface_ids: vec![1],
            direction: LoadDirection::GlobalZ,
            magnitude: cemp_units::Pressure::newtons_per_square_meter(-4500.0),
            comment: None,
        }],
        line_loads: vec![cemp_structural::StructuralLineLoad {
            id: 1,
            load_case_id: 1,
            line_ids: vec![2],
            direction: LoadDirection::GlobalX,
            magnitude: ForcePerLength::newtons_per_meter(1200.0),
            comment: None,
        }],
        temperature_loads: vec![cemp_structural::StructuralTemperatureLoad {
            id: 1,
            load_case_id: 1,
            target: cemp_structural::TemperatureLoadTarget::Members {
                member_ids: vec![1],
            },
            uniform_temperature_change: cemp_units::TemperatureDelta::kelvin(18.0),
            temperature_gradient: Some(cemp_units::TemperatureDelta::kelvin(4.0)),
            comment: None,
        }],
        stability_analysis_settings: vec![cemp_structural::StructuralStabilityAnalysisSettings {
            id: 1,
            name: "Buckling 4".to_string(),
            analysis_type: cemp_structural::StabilityAnalysisType::EigenvalueMethod,
            number_of_lowest_eigenvalues: 4,
            critical_load_factor_limit: None,
            comment: None,
        }],
        response_spectra: vec![cemp_structural::StructuralResponseSpectrum {
            id: 1,
            name: "Design Spectrum".to_string(),
            damping_ratio: cemp_units::DampingRatio::try_new(0.05).unwrap(),
            points: vec![
                cemp_structural::ResponseSpectrumPoint {
                    period: cemp_units::Time::seconds(0.0),
                    acceleration: cemp_units::Acceleration::meters_per_second_squared(3.92),
                },
                cemp_structural::ResponseSpectrumPoint {
                    period: cemp_units::Time::seconds(0.5),
                    acceleration: cemp_units::Acceleration::meters_per_second_squared(9.81),
                },
            ],
            comment: None,
        }],
        spectral_analysis_settings: vec![],
    };

    let rel_model_path = "models/h5_large_extended.json";
    let model_abs = td.path().join(rel_model_path);
    std::fs::create_dir_all(model_abs.parent().unwrap()).unwrap();
    let bytes = serde_json::to_vec(&ext).unwrap();
    assert!(
        bytes.len() > 1024 * 1024,
        "test fixture must exceed 1 MiB to exercise H2 file-ref offload ({} bytes)",
        bytes.len()
    );
    std::fs::write(&model_abs, &bytes).unwrap();

    // Preview using workspace `model_file`
    let preview = preview_rfem_model_workflow(
        td.path(),
        &RfemModelPreviewParams {
            host: None,
            port: None,
            target_model_name: "CEMP_H5_LARGE_MODEL".to_string(),
            model: None,
            model_file: Some(rel_model_path.to_string()),
            project_id: Some("PRJ-H5".to_string()),
            revision: Some("1".to_string()),
        },
    )
    .expect("preview via model_file must succeed");
    assert!(preview.extended_summary.is_some());
    assert_eq!(preview.extended_summary.as_ref().unwrap().surface_count, 1);

    // Apply via `model_file` (>1 MiB payload crosses stdio IPC via H2 file-ref offload)
    let apply_report = apply_rfem_model_workflow(
        td.path(),
        &RfemModelApplyParams {
            host: None,
            port: None,
            target_model_name: "CEMP_H5_LARGE_MODEL".to_string(),
            model: None,
            model_file: Some(rel_model_path.to_string()),
            project_id: Some("PRJ-H5".to_string()),
            revision: Some("1".to_string()),
            approval_token: preview.approval_token,
            approved: true,
            client_authorization_reference: Some("h5-file-ref-test".to_string()),
        },
    )
    .await
    .expect("apply via model_file + H2 file-ref IPC offload must succeed");

    assert_eq!(apply_report.status, "MOCK_VERIFIED");
    assert_eq!(apply_report.created_counts.get("surface_loads"), Some(&1));
    assert_eq!(apply_report.created_counts.get("line_loads"), Some(&1));
    assert_eq!(
        apply_report.created_counts.get("temperature_loads"),
        Some(&1)
    );
    assert_eq!(
        apply_report
            .created_counts
            .get("stability_analysis_settings"),
        Some(&1)
    );
}

#[tokio::test]
async fn test_h5_dynamic_results_extract_and_model_export_workflows() {
    if !cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let _key = TestKeyGuard::new();
    let _mock_solver = ScopedEnvVar::set("CEMP_TEST_MOCK_SOLVER", std::ffi::OsStr::new("1"));
    let _mock_export = ScopedEnvVar::set("CEMP_TEST_MOCK_MODEL_EXPORT", std::ffi::OsStr::new("1"));
    let td = tempdir().expect("tempdir");

    std::fs::write(
        td.path().join("manifest.json"),
        serde_json::to_vec_pretty(&cemp_project::ArtifactManifest::new("PRJ-H5", 1)).unwrap(),
    )
    .unwrap();

    // 1. Dynamic Results Extract Workflow (with preview approval token + manifest registration)
    let dyn_preview = preview_rfem_results_workflow(
        td.path(),
        &RfemResultsPreviewParams {
            host: None,
            port: None,
            target_model_name: "CEMP_H5_DYN_MODEL".to_string(),
            expected_model_id: Some("4f97ca73-98b6-409e-a469-ae86570b3868".to_string()),
            loading_filter: None,
            output_path: Some("results/h5_dynamic_bundle.json".to_string()),
            include_surface_results: true,
            include_dynamic: true,
            display_length_unit: None,
            display_angle_unit: None,
            display_force_unit: None,
            display_moment_unit: None,
            project_id: Some("PRJ-H5".to_string()),
            revision: Some("1".to_string()),
        },
    )
    .expect("results preview");
    assert!(dyn_preview
        .planned_result_types
        .contains(&"MODAL_ANALYSIS_NODES_MODE_SHAPE".to_string()));
    assert!(dyn_preview
        .planned_result_types
        .contains(&"STATIC_ANALYSIS_SURFACES_BASIC_INTERNAL_FORCES_GRID_POINTS".to_string()));

    let dyn_report = extract_rfem_dynamic_results_workflow(
        td.path(),
        &RfemDynamicResultsExtractParams {
            host: None,
            port: None,
            target_model_name: "CEMP_H5_DYN_MODEL".to_string(),
            expected_model_id: Some("4f97ca73-98b6-409e-a469-ae86570b3868".to_string()),
            modal_setting_id: Some(1),
            time_history_case_ids: Some(vec![1]),
            output_path: Some("results/h5_dynamic_bundle.json".to_string()),
            project_id: Some("PRJ-H5".to_string()),
            revision: Some("1".to_string()),
            approved: true,
            approval_token: dyn_preview.approval_token.clone(),
        },
    )
    .await
    .expect("dynamic results extract workflow");
    assert_eq!(dyn_report.status, "DYNAMIC_RESULTS_EXTRACTED_VERIFIED");
    assert!(dyn_report.readback_verified);
    assert!(dyn_report.manifest_registered);
    assert!(!dyn_report.bundle.result_set.modal_results[0]
        .mode_shapes
        .is_empty());

    // 2. Fail-closed DXF export preview
    let dxf_err = preview_rfem_export_workflow(
        td.path(),
        &RfemExportPreviewParams {
            host: None,
            port: None,
            target_model_name: "CEMP_H5_DYN_MODEL".to_string(),
            expected_model_id: None,
            export_format: "dxf".to_string(),
            output_path: "exports/model.dxf".to_string(),
            printout_report_no: None,
            table_type: None,
            project_id: Some("PRJ-H5".to_string()),
            revision: Some("1".to_string()),
        },
    );
    assert!(dxf_err.is_err(), "DXF export must fail closed");

    // 3. IFC Export Preview + Apply
    let exp_preview = preview_rfem_export_workflow(
        td.path(),
        &RfemExportPreviewParams {
            host: None,
            port: None,
            target_model_name: "CEMP_H5_DYN_MODEL".to_string(),
            expected_model_id: Some("4f97ca73-98b6-409e-a469-ae86570b3868".to_string()),
            export_format: "ifc".to_string(),
            output_path: "exports/h5_model.ifc".to_string(),
            printout_report_no: None,
            table_type: None,
            project_id: Some("PRJ-H5".to_string()),
            revision: Some("1".to_string()),
        },
    )
    .expect("export preview");

    let exp_report = apply_rfem_export_workflow(
        td.path(),
        &RfemExportApplyParams {
            host: None,
            port: None,
            target_model_name: "CEMP_H5_DYN_MODEL".to_string(),
            expected_model_id: Some("4f97ca73-98b6-409e-a469-ae86570b3868".to_string()),
            export_format: "ifc".to_string(),
            output_path: "exports/h5_model.ifc".to_string(),
            printout_report_no: None,
            table_type: None,
            project_id: Some("PRJ-H5".to_string()),
            revision: Some("1".to_string()),
            approved: true,
            approval_token: exp_preview.approval_token,
        },
    )
    .await
    .expect("export apply");
    assert_eq!(exp_report.status, "EXPORT_COMPLETED");
    assert!(exp_report.manifest_registered);
    assert!(exp_report.persisted_bytes > 0);
}
