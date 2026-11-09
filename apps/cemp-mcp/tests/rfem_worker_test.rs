//! Integration tests for RFEM 6 Python worker (M6.1).

use cemp_mcp::workers::rfem::{
    build_rfem_worker_spec, locate_rfem_python_exe, locate_rfem_worker_script,
    CAP_RFEM_APPLICATION_INFO, CAP_RFEM_HEALTH, RFEM_WORKER_ID,
};
use cemp_mcp::workflows::rfem::{
    get_rfem_application_info_workflow, get_rfem_health_workflow, RfemApplicationInfoParams,
    RfemHealthParams, RfemWorkflowError,
};
use tempfile::tempdir;

static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[test]
fn test_locate_python_and_worker_script() {
    let python_exe = locate_rfem_python_exe();
    assert!(
        python_exe.is_some(),
        "Python interpreter should be located (either bundled RFEM or system python)"
    );
    let p = python_exe.unwrap();
    assert!(p.is_file(), "Located python path must be an existing file");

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
}

#[test]
fn test_rfem_worker_spec_validation() {
    let td = tempdir().expect("tempdir");
    let python_exe = locate_rfem_python_exe().expect("python exe");
    let worker_script = locate_rfem_worker_script().expect("worker script");

    let spec = build_rfem_worker_spec(&python_exe, &worker_script, td.path());
    assert_eq!(spec.worker_id, RFEM_WORKER_ID);
    assert_eq!(spec.allowed_capabilities.len(), 2);

    let cap_ids: Vec<&str> = spec
        .allowed_capabilities
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert!(cap_ids.contains(&CAP_RFEM_HEALTH));
    assert!(cap_ids.contains(&CAP_RFEM_APPLICATION_INFO));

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
