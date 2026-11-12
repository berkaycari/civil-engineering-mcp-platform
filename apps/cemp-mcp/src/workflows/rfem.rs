//! RFEM 6 API Connectivity & Workflows (M6.1 - M6.3).

use crate::workers::audit::WorkerAuditLog;
use crate::workers::registry::WorkerRegistry;
pub use crate::workers::rfem::{
    locate_rfem_python_exe, locate_rfem_worker_script, register_rfem_worker,
    validate_rfem_endpoint, ApprovalLedger, RfemApplicationInfoParams, RfemApplicationInfoReport,
    RfemHealthParams, RfemHealthReport, RfemInspectModelParams, RfemInspectModelReport,
    RfemModelApplyParams, RfemModelApplyReport, RfemModelApprovalToken, RfemModelPreviewParams,
    RfemModelPreviewReport, RfemVerificationReport, CAP_RFEM_APPLICATION_INFO, CAP_RFEM_HEALTH,
    CAP_RFEM_MODEL_INSPECT, CAP_RFEM_MODEL_MUTATE, RFEM_WORKER_ID,
};
use crate::workers::runtime::{WorkerExecutionRequest, WorkerRuntime};
use cemp_adapter_api::{OperationContext, OperationState, PermissionContext, PermissionScope};
use sha2::Digest;
use std::collections::BTreeMap;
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

    #[error(
        "Explicit approval ('approved: true') is mandatory before applying RFEM model mutations."
    )]
    ApprovalRequired,

    #[error("Invalid approval token: {0}")]
    InvalidApprovalToken(String),

    #[error("Structural model validation failed: {0}")]
    ModelValidation(String),

    #[error("Closed-loop readback verification failed: {0}")]
    VerificationFailed(String),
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
                "health inspection failed without error details",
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

/// Orchestrates the `cemp_model_preview` / `cemp_rfem_model_preview` workflow.
pub fn preview_rfem_model_workflow(
    _workspace: &Path,
    params: &RfemModelPreviewParams,
) -> Result<RfemModelPreviewReport, RfemWorkflowError> {
    validate_rfem_endpoint(params.host.as_deref(), params.port)
        .map_err(RfemWorkflowError::EndpointSecurity)?;

    let target_name = params.target_model_name.trim();
    if target_name.is_empty() {
        return Err(RfemWorkflowError::ModelValidation(
            "target_model_name cannot be empty or whitespace".to_string(),
        ));
    }

    // 1. Strict structural model validation
    let validation_res = params.model.validate();
    let validation_passed = validation_res.is_ok();
    let diagnostics = match &validation_res {
        Ok(()) => Vec::new(),
        Err(e) => vec![e.to_string()],
    };

    if !validation_passed {
        return Err(RfemWorkflowError::ModelValidation(format!(
            "Cannot preview invalid structural model: {:?}",
            diagnostics
        )));
    }

    let summary = params.model.summary();
    let project_id = params.project_id.as_deref().unwrap_or("DEFAULT").trim();
    let revision = params.revision.as_deref().unwrap_or("1").trim();
    let endpoint = format!(
        "{}:{}",
        params.host.as_deref().unwrap_or("127.0.0.1"),
        params.port.unwrap_or(9000)
    );

    // 2. Canonical plan hash computation over the entire structural model
    let plan_canonical = serde_json::to_string(&params.model)
        .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;
    let plan_hash = format!("{:x}", sha2::Sha256::digest(plan_canonical.as_bytes()));

    // 3. Dynamic Core request estimation based on entity categories to read back
    let mut categories_to_read = 0;
    if !params.model.nodes.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.lines.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.members.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.materials.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.cross_sections.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.nodal_supports.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.member_hinges.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.static_analysis_settings.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.load_cases.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.load_combinations.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.nodal_forces.is_empty() || !params.model.nodal_moments.is_empty() {
        categories_to_read += 1;
    }
    if !params.model.member_loads.is_empty() {
        categories_to_read += 1;
    }

    let estimated_core_requests = 3 + categories_to_read;

    // Quota guard: reject plans that exceed safe request budget
    const MAX_CORE_REQUEST_BUDGET: u32 = 25;
    if estimated_core_requests > MAX_CORE_REQUEST_BUDGET {
        return Err(RfemWorkflowError::ModelValidation(format!(
            "Estimated Core requests ({estimated_core_requests}) exceed configured budget limit ({MAX_CORE_REQUEST_BUDGET})"
        )));
    }

    // 4. Issue authenticated HMAC-SHA256 approval token with 1 hour TTL
    let approval_token = RfemModelApprovalToken::generate(
        &plan_hash,
        target_name,
        project_id,
        revision,
        &endpoint,
        estimated_core_requests,
        3600,
    )
    .map_err(RfemWorkflowError::ModelValidation)?;

    Ok(RfemModelPreviewReport {
        target_model_name: target_name.to_string(),
        project_id: project_id.to_string(),
        revision: revision.to_string(),
        summary,
        validation_passed,
        diagnostics,
        estimated_core_requests,
        plan_hash,
        approval_token,
    })
}

/// Orchestrates the `cemp_model_apply` / `cemp_rfem_model_apply` workflow.
pub async fn apply_rfem_model_workflow(
    workspace: &Path,
    params: &RfemModelApplyParams,
) -> Result<RfemModelApplyReport, RfemWorkflowError> {
    // 1. Enforce explicit human approval
    if !params.approved {
        return Err(RfemWorkflowError::ApprovalRequired);
    }

    validate_rfem_endpoint(params.host.as_deref(), params.port)
        .map_err(RfemWorkflowError::EndpointSecurity)?;

    if !cfg!(windows) {
        return Err(RfemWorkflowError::UnsupportedPlatform(
            "RFEM 6 worker requires Windows/x86_64 host platform.".to_string(),
        ));
    }

    let target_name = params.target_model_name.trim();
    if target_name.is_empty() {
        return Err(RfemWorkflowError::ModelValidation(
            "target_model_name cannot be empty or whitespace".to_string(),
        ));
    }

    // 2. Validate model
    params
        .model
        .validate()
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;

    let project_id = params.project_id.as_deref().unwrap_or("DEFAULT").trim();
    let revision = params.revision.as_deref().unwrap_or("1").trim();
    let endpoint = format!(
        "{}:{}",
        params.host.as_deref().unwrap_or("127.0.0.1"),
        params.port.unwrap_or(9000)
    );

    // 3. Verify plan hash against current model (detect model tampering after preview)
    let plan_canonical = serde_json::to_string(&params.model)
        .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;
    let current_plan_hash = format!("{:x}", sha2::Sha256::digest(plan_canonical.as_bytes()));

    params
        .approval_token
        .verify(
            &current_plan_hash,
            target_name,
            project_id,
            revision,
            &endpoint,
            params.approval_token.estimated_core_requests,
        )
        .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    // 4. Host-controlled replay protection: consume nonce BEFORE dispatching mutation
    ApprovalLedger::consume_nonce(Some(workspace), &params.approval_token.nonce)
        .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    // 5. Start worker and dispatch mutation operation
    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;

    let mut runtime = create_rfem_worker_runtime(workspace, &python_exe, &worker_script)?;
    runtime
        .start_worker(RFEM_WORKER_ID)
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(format!("Failed to start worker: {e}")))?;

    let payload = serde_json::json!({
        "host": params.host.as_deref().unwrap_or("127.0.0.1"),
        "port": params.port.unwrap_or(9000),
        "target_model_name": target_name,
        "plan": params.model,
        "project_id": project_id,
        "revision": revision,
    });

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: format!("op-rfem-mutate-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_RFEM_MODEL_MUTATE.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: Some(format!(
                    "token:{}",
                    params.approval_token.token_signature
                )),
            },
            timeout_ms: 60_000,
            payload,
        })
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    let _ = runtime
        .stop_worker(RFEM_WORKER_ID, "workflow completed")
        .await;

    if outcome.state == OperationState::Succeeded {
        let raw_report: serde_json::Value = outcome.data.unwrap_or_default();
        let status = raw_report["status"]
            .as_str()
            .unwrap_or("MUTATION_APPLIED")
            .to_string();
        let execution_mode = raw_report["execution_mode"]
            .as_str()
            .unwrap_or(if status == "MOCK_VERIFIED" {
                "mock"
            } else {
                "live"
            })
            .to_string();
        let target_model_name = raw_report["target_model_name"]
            .as_str()
            .unwrap_or(target_name)
            .to_string();
        let rfem_model_id = raw_report["model_id"].as_str().map(|s| s.to_string());
        let core_requests_consumed =
            raw_report["core_requests_consumed"].as_u64().unwrap_or(0) as u32;
        let service_requests_consumed = raw_report["service_requests_consumed"]
            .as_u64()
            .unwrap_or(0) as u32;
        let dlubal_subscription_requests_before =
            raw_report["dlubal_subscription_requests_before"].as_i64();
        let dlubal_subscription_requests_after =
            raw_report["dlubal_subscription_requests_after"].as_i64();

        let created_counts: BTreeMap<String, usize> =
            serde_json::from_value(raw_report["created_counts"].clone()).unwrap_or_default();

        let warnings: Vec<String> =
            serde_json::from_value(raw_report["warnings"].clone()).unwrap_or_default();

        let verification: RfemVerificationReport =
            serde_json::from_value(raw_report["verification"].clone()).map_err(|e| {
                RfemWorkflowError::Serialization(format!("verification parsing failed: {e}"))
            })?;

        if verification.status != "VERIFIED_MATCH" {
            return Err(RfemWorkflowError::VerificationFailed(format!(
                "Readback verification detected discrepancies: {:?}",
                verification.discrepancies
            )));
        }

        let summary = params.model.summary();

        Ok(RfemModelApplyReport {
            status,
            execution_mode,
            target_model_name,
            rfem_model_id,
            project_id: project_id.to_string(),
            revision: revision.to_string(),
            created_counts,
            warnings,
            core_requests_consumed,
            service_requests_consumed,
            dlubal_subscription_requests_before,
            dlubal_subscription_requests_after,
            verification,
            summary,
        })
    } else {
        let err = outcome.error.unwrap_or_else(|| {
            cemp_adapter_api::StructuredWorkerError::new(
                "ERR_OPERATION_FAILED",
                "create_and_populate_model failed without error details",
            )
        });
        Err(RfemWorkflowError::OperationFailed {
            code: err.code,
            message: err.message,
        })
    }
}
