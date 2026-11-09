//! RFEM 6 API Connectivity & Health Workflows (M6.1).

use crate::workers::audit::WorkerAuditLog;
use crate::workers::registry::WorkerRegistry;
pub use crate::workers::rfem::{
    locate_rfem_python_exe, locate_rfem_worker_script, register_rfem_worker,
    validate_rfem_endpoint, RfemApplicationInfoParams, RfemApplicationInfoReport, RfemHealthParams,
    RfemHealthReport, RfemInspectModelParams, RfemInspectModelReport, CAP_RFEM_APPLICATION_INFO,
    CAP_RFEM_HEALTH, CAP_RFEM_MODEL_INSPECT, RFEM_WORKER_ID,
};
use crate::workers::runtime::{WorkerExecutionRequest, WorkerRuntime};
use cemp_adapter_api::{OperationContext, OperationState, PermissionContext, PermissionScope};
use std::path::Path;
use thiserror::Error;

/// Typed workflow errors for RFEM operations.
#[derive(Debug, Error)]
pub enum RfemWorkflowError {
    #[error("RFEM worker requires Windows/x86_64 host platform: {0}")]
    UnsupportedPlatform(String),

    #[error("RFEM Python interpreter was not found. Configure CEMP_RFEM_PYTHON_EXE or install RFEM 6 with bundled Python.")]
    PythonExecutableNotFound,

    #[error("RFEM worker script was not found. Checked workers/rfem-python/cemp_rfem_worker.py.")]
    WorkerScriptNotFound,

    #[error("Worker runtime error: {0}")]
    WorkerRuntime(String),

    #[error("Serialization error: {0}")]
    Serialization(String),

    #[error("RFEM operation failed: code={code}, message={message}")]
    OperationFailed { code: String, message: String },

    #[error("Endpoint security violation: {0}")]
    EndpointSecurity(String),
}

/// Helper to create and initialize the worker runtime for RFEM.
fn create_rfem_worker_runtime(
    workspace: &Path,
    python_exe: &Path,
    worker_script: &Path,
) -> Result<WorkerRuntime, RfemWorkflowError> {
    let mut trusted_roots = Vec::new();
    if let Some(parent) = python_exe.parent() {
        trusted_roots.push(parent.to_path_buf());
    }
    if let Some(script_parent) = worker_script.parent() {
        trusted_roots.push(script_parent.to_path_buf());
    }
    trusted_roots.push(workspace.to_path_buf());

    let working_roots = vec![workspace.to_path_buf()];

    let mut registry = WorkerRegistry::new(trusted_roots, working_roots, WorkerAuditLog::new(64))
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    register_rfem_worker(&mut registry, python_exe, worker_script, workspace)
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    Ok(WorkerRuntime::new(registry, Some(workspace.to_path_buf())))
}

/// Orchestrates the `cemp_rfem_health` workflow.
pub async fn get_rfem_health_workflow(
    workspace: &Path,
    params: &RfemHealthParams,
) -> Result<RfemHealthReport, RfemWorkflowError> {
    validate_rfem_endpoint(params.host.as_deref(), params.port)
        .map_err(RfemWorkflowError::EndpointSecurity)?;

    if !cfg!(windows) {
        return Ok(RfemHealthReport {
            status: "UNSUPPORTED_PLATFORM".to_string(),
            installed: false,
            rfem_executable: None,
            process_running: false,
            grpc_port_reachable: false,
            grpc_endpoint: format!(
                "{}:{}",
                params.host.as_deref().unwrap_or("127.0.0.1"),
                params.port.unwrap_or(9000)
            ),
            api_key_configured: false,
            key_source: "NONE".to_string(),
            details: "RFEM 6 worker requires Windows/x86_64 host platform.".to_string(),
        });
    }

    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;

    let mut runtime = create_rfem_worker_runtime(workspace, &python_exe, &worker_script)?;
    runtime
        .start_worker(RFEM_WORKER_ID)
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(format!("Failed to start worker: {e}")))?;

    let payload = serde_json::to_value(params)
        .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: format!("op-rfem-health-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_RFEM_HEALTH.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 10_000,
            payload,
        })
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    let _ = runtime
        .stop_worker(RFEM_WORKER_ID, "workflow completed")
        .await;

    if outcome.state == OperationState::Succeeded {
        let report: RfemHealthReport = serde_json::from_value(outcome.data.unwrap_or_default())
            .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;
        Ok(report)
    } else {
        let err = outcome.error.unwrap_or_else(|| {
            cemp_adapter_api::StructuredWorkerError::new(
                "ERR_OPERATION_FAILED",
                "Health diagnostic operation failed without error details",
            )
        });
        Err(RfemWorkflowError::OperationFailed {
            code: err.code,
            message: err.message,
        })
    }
}

/// Orchestrates the `cemp_rfem_application_info` workflow.
pub async fn get_rfem_application_info_workflow(
    workspace: &Path,
    params: &RfemApplicationInfoParams,
) -> Result<RfemApplicationInfoReport, RfemWorkflowError> {
    validate_rfem_endpoint(params.host.as_deref(), params.port)
        .map_err(RfemWorkflowError::EndpointSecurity)?;

    if !cfg!(windows) {
        return Err(RfemWorkflowError::UnsupportedPlatform(
            "RFEM 6 worker requires Windows/x86_64 host platform.".to_string(),
        ));
    }

    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;

    let mut runtime = create_rfem_worker_runtime(workspace, &python_exe, &worker_script)?;
    runtime
        .start_worker(RFEM_WORKER_ID)
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(format!("Failed to start worker: {e}")))?;

    let payload = serde_json::to_value(params)
        .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: format!("op-rfem-appinfo-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_RFEM_APPLICATION_INFO.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 10_000,
            payload,
        })
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    let _ = runtime
        .stop_worker(RFEM_WORKER_ID, "workflow completed")
        .await;

    if outcome.state == OperationState::Succeeded {
        let report: RfemApplicationInfoReport =
            serde_json::from_value(outcome.data.unwrap_or_default())
                .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;
        Ok(report)
    } else {
        let err = outcome.error.unwrap_or_else(|| {
            cemp_adapter_api::StructuredWorkerError::new(
                "ERR_OPERATION_FAILED",
                "get_application_info failed without error details",
            )
        });
        Err(RfemWorkflowError::OperationFailed {
            code: err.code,
            message: err.message,
        })
    }
}

/// Orchestrates the `cemp_rfem_inspect_model` workflow.
pub async fn inspect_rfem_model_workflow(
    workspace: &Path,
    params: &RfemInspectModelParams,
) -> Result<RfemInspectModelReport, RfemWorkflowError> {
    validate_rfem_endpoint(params.host.as_deref(), params.port)
        .map_err(RfemWorkflowError::EndpointSecurity)?;

    if !cfg!(windows) {
        return Err(RfemWorkflowError::UnsupportedPlatform(
            "RFEM 6 worker requires Windows/x86_64 host platform.".to_string(),
        ));
    }

    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;

    let mut runtime = create_rfem_worker_runtime(workspace, &python_exe, &worker_script)?;
    runtime
        .start_worker(RFEM_WORKER_ID)
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(format!("Failed to start worker: {e}")))?;

    let payload = serde_json::to_value(params)
        .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: format!("op-rfem-inspect-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_RFEM_MODEL_INSPECT.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 30_000,
            payload,
        })
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    let _ = runtime
        .stop_worker(RFEM_WORKER_ID, "workflow completed")
        .await;

    if outcome.state == OperationState::Succeeded {
        let model: cemp_structural::StructuralModel =
            serde_json::from_value(outcome.data.unwrap_or_default())
                .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;

        let summary = model.summary();
        let validation_res = model.validate();
        let validation_passed = validation_res.is_ok();
        let diagnostics = match validation_res {
            Ok(()) => Vec::new(),
            Err(e) => vec![e.to_string()],
        };

        Ok(RfemInspectModelReport {
            model,
            summary,
            validation_passed,
            diagnostics,
        })
    } else {
        let err = outcome.error.unwrap_or_else(|| {
            cemp_adapter_api::StructuredWorkerError::new(
                "ERR_OPERATION_FAILED",
                "inspect_model failed without error details",
            )
        });
        Err(RfemWorkflowError::OperationFailed {
            code: err.code,
            message: err.message,
        })
    }
}
