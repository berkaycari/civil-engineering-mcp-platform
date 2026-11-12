//! RFEM 6 API Connectivity & Workflows (M6.1 - M6.4).

use crate::workers::audit::WorkerAuditLog;
use crate::workers::registry::WorkerRegistry;
pub use crate::workers::rfem::{
    locate_rfem_python_exe, locate_rfem_worker_script, register_rfem_worker,
    validate_rfem_endpoint, ApprovalLedger, RfemAnalysisRunParams, RfemAnalysisRunReport,
    RfemApplicationInfoParams, RfemApplicationInfoReport, RfemHealthParams, RfemHealthReport,
    RfemInspectModelParams, RfemInspectModelReport, RfemModelApplyParams, RfemModelApplyReport,
    RfemModelApprovalToken, RfemModelPreviewParams, RfemModelPreviewReport, RfemVerificationReport,
    CAP_RFEM_ANALYSIS_RUN, CAP_RFEM_APPLICATION_INFO, CAP_RFEM_HEALTH, CAP_RFEM_MODEL_INSPECT,
    CAP_RFEM_MODEL_MUTATE, RFEM_WORKER_ID,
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
                    "token:{}|client_ref:{}",
                    params.approval_token.token_signature,
                    params
                        .client_authorization_reference
                        .as_deref()
                        .unwrap_or("none")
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
        let core_requests_attempted = raw_report["core_requests_attempted"]
            .as_u64()
            .map(|v| v as u32);
        let core_requests_failed = raw_report["core_requests_failed"]
            .as_u64()
            .map(|v| v as u32);
        let service_requests_attempted = raw_report["service_requests_attempted"]
            .as_u64()
            .map(|v| v as u32);
        let service_requests_failed = raw_report["service_requests_failed"]
            .as_u64()
            .map(|v| v as u32);
        let dlubal_subscription_requests_before =
            raw_report["dlubal_subscription_requests_before"].as_i64();
        let dlubal_subscription_requests_after =
            raw_report["dlubal_subscription_requests_after"].as_i64();
        let dlubal_subscription_counter_delta =
            raw_report["dlubal_subscription_counter_delta"].as_i64();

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
            core_requests_attempted,
            core_requests_failed,
            service_requests_attempted,
            service_requests_failed,
            dlubal_subscription_requests_before,
            dlubal_subscription_requests_after,
            dlubal_subscription_counter_delta,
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

/// Canonical 2D Portal Frame Benchmark Model for testing, diagnostics, and acceptance harnesses.
pub fn create_benchmark_portal_frame() -> cemp_structural::StructuralModel {
    use cemp_structural::*;
    use cemp_units::{
        Area, Density, Force, ForcePerLength, Length, Moment, SecondMomentOfArea, SpecificWeight,
        Stress,
    };

    StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: "CEMP Benchmark Portal Frame".to_string(),
            model_id: Some("PORTAL-M63".to_string()),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some("RFEM 6.16".to_string()),
            comment: Some("M6.3 canonical benchmark portal frame model".to_string()),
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
            poisson_ratio: 0.3,
            unit_weight: SpecificWeight::newton_per_cubic_meter(78500.0),
            density: Some(Density::kilogram_per_cubic_meter(7850.0)),
            thermal_expansion_coefficient: Some(1.2e-5),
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
            shear_area_y: Some(Area::square_meters(0.003)),
            shear_area_z: Some(Area::square_meters(0.003)),
            moment_of_inertia_y: SecondMomentOfArea::meters4(5.696e-5),
            moment_of_inertia_z: SecondMomentOfArea::meters4(2.003e-5),
            torsion_constant: SecondMomentOfArea::meters4(5.928e-7),
            comment: None,
        }],
        member_hinges: vec![StructuralMemberHinge {
            id: 1,
            axial_x: HingeRelease::Fixed,
            shear_y: HingeRelease::Fixed,
            shear_z: HingeRelease::Fixed,
            torsion_x: HingeRelease::Fixed,
            bending_y: HingeRelease::Free,
            bending_z: HingeRelease::Free,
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
                rotation_angle_rad: 0.0,
                comment: None,
            },
            StructuralMember {
                id: 2,
                line_id: 2,
                member_type: MemberType::Beam,
                section_id: 1,
                start_hinge_id: Some(1),
                end_hinge_id: Some(1),
                rotation_angle_rad: 0.0,
                comment: None,
            },
            StructuralMember {
                id: 3,
                line_id: 3,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: 0.0,
                comment: None,
            },
        ],
        nodal_supports: vec![
            StructuralNodalSupport {
                id: 1,
                node_ids: vec![1],
                translation_x: SupportSpring::Fixed,
                translation_y: SupportSpring::Fixed,
                translation_z: SupportSpring::Fixed,
                rotation_x: SupportSpring::Fixed,
                rotation_y: SupportSpring::Fixed,
                rotation_z: SupportSpring::Fixed,
                comment: None,
            },
            StructuralNodalSupport {
                id: 2,
                node_ids: vec![4],
                translation_x: SupportSpring::Fixed,
                translation_y: SupportSpring::Fixed,
                translation_z: SupportSpring::Fixed,
                rotation_x: SupportSpring::Free,
                rotation_y: SupportSpring::Free,
                rotation_z: SupportSpring::Free,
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
                self_weight_factor: [0.0, 0.0, -1.0],
                static_analysis_setting_id: Some(1),
                comment: None,
            },
            StructuralLoadCase {
                id: 2,
                name: "Imposed Load".to_string(),
                action_category: LoadActionCategory::Variable,
                self_weight_active: false,
                self_weight_factor: [0.0, 0.0, 0.0],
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
                    factor: 1.35,
                },
                LoadCombinationItem {
                    load_case_id: 2,
                    factor: 1.5,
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

/// Helper to construct human-reviewable, non-secret preview details for the harness CLI.
/// Does not leak signing keys, HMAC signatures, or secret tokens.
pub fn build_harness_preview_details(preview: &RfemModelPreviewReport) -> serde_json::Value {
    let summary = &preview.summary;
    serde_json::json!({
        "status": "PREVIEW_READY",
        "mutation_executed": false,
        "target_model_name": preview.target_model_name,
        "project_id": preview.project_id,
        "revision": preview.revision,
        "plan_hash": preview.plan_hash,
        "validation_passed": preview.validation_passed,
        "entity_counts": {
            "nodes": summary.node_count,
            "lines": summary.line_count,
            "members": summary.member_count,
            "materials": summary.material_count,
            "cross_sections": summary.cross_section_count,
            "nodal_supports": summary.nodal_support_count,
            "member_hinges": summary.member_hinge_count,
            "static_analysis_settings": summary.static_analysis_settings_count,
            "load_cases": summary.load_case_count,
            "load_combinations": summary.load_combination_count,
            "nodal_forces": summary.nodal_force_count,
            "nodal_moments": summary.nodal_moment_count,
            "member_loads": summary.member_load_count,
        },
        "estimated_core_requests": preview.estimated_core_requests,
        "confirmation_phrase": build_confirmation_phrase(&preview.target_model_name, &preview.plan_hash),
        "apply_command": format!(
            "cargo run -p cemp-mcp --bin cemp-rfem-harness -- --apply-live --target-model-name {} --expected-plan-hash {}",
            preview.target_model_name, preview.plan_hash
        )
    })
}

/// Validates that the expected plan hash matches the actual plan hash (case-insensitive, trimmed).
pub fn validate_harness_plan_hash(expected: &str, actual: &str) -> Result<(), String> {
    let exp = expected.trim();
    let act = actual.trim();
    if exp.is_empty() {
        return Err("expected_plan_hash cannot be empty".to_string());
    }
    if exp.eq_ignore_ascii_case(act) {
        Ok(())
    } else {
        Err(format!(
            "Plan hash mismatch: expected '{}', actual '{}'",
            exp, act
        ))
    }
}

/// Builds the canonical operator confirmation phrase for live model creation.
/// Phrase format: `CREATE <TARGET_MODEL_NAME> <HASH_PREFIX>` (where HASH_PREFIX is first 8 characters).
pub fn build_confirmation_phrase(target_model_name: &str, plan_hash: &str) -> String {
    let prefix_len = plan_hash.len().min(8);
    let hash_prefix = &plan_hash[..prefix_len];
    format!("CREATE {} {}", target_model_name.trim(), hash_prefix)
}

/// Verifies whether the operator's input exactly matches the canonical confirmation phrase.
pub fn verify_confirmation_phrase(target_model_name: &str, plan_hash: &str, input: &str) -> bool {
    let expected = build_confirmation_phrase(target_model_name, plan_hash);
    input.trim() == expected
}

/// Classifies the apply workflow result into a truthful status string and harness exit code.
///
/// Exit codes:
/// - 0: `VERIFIED_MATCH` (or `PREFLIGHT_PASSED` / `PREVIEW_READY`)
/// - 7: `DISCREPANCY_DETECTED` (readback verification detected discrepancies)
/// - 8: `RECONCILIATION_REQUIRED` (partial mutation failure)
/// - 1: Generic workflow failure
pub fn classify_apply_outcome(
    result: &Result<RfemModelApplyReport, RfemWorkflowError>,
) -> (&'static str, i32) {
    match result {
        Ok(report) => {
            if report.verification.status == "VERIFIED_MATCH"
                || report.status == "MOCK_VERIFIED"
                || (report.status == "MUTATION_APPLIED"
                    && report.verification.discrepancies.is_empty())
            {
                ("VERIFIED_MATCH", 0)
            } else if report.verification.status == "DISCREPANCY_DETECTED"
                || !report.verification.discrepancies.is_empty()
            {
                ("DISCREPANCY_DETECTED", 7)
            } else if report.verification.status == "RECONCILIATION_REQUIRED" {
                ("RECONCILIATION_REQUIRED", 8)
            } else {
                ("MUTATION_APPLIED", 0)
            }
        }
        Err(RfemWorkflowError::VerificationFailed(_)) => ("DISCREPANCY_DETECTED", 7),
        Err(RfemWorkflowError::OperationFailed { code, message }) => {
            if code == "ERR_MODEL_MUTATE_PARTIAL_FAILURE"
                || code.contains("RECONCILIATION")
                || message.contains("reconciliation_required")
            {
                ("RECONCILIATION_REQUIRED", 8)
            } else {
                ("OPERATION_FAILED", 1)
            }
        }
        Err(_) => ("WORKFLOW_FAILED", 1),
    }
}

/// Orchestrates finite-element linear static analysis calculation on RFEM 6 (M6.4).
///
/// Tracks execution using `cemp_structural::SolverLifecycleStateMachine`,
/// recording audit transitions:
/// `NotStarted` -> `Preflight` -> `Submitted` -> `Running` -> `Completed` / `Failed` / `TimedOut`.
pub async fn run_rfem_analysis_workflow(
    workspace: &Path,
    params: &RfemAnalysisRunParams,
) -> Result<RfemAnalysisRunReport, RfemWorkflowError> {
    // 1. Mandatory approval check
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

    // 2. Lifecycle state machine initialization
    let mut sm = cemp_structural::SolverLifecycleStateMachine::new();
    let start_epoch_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?
        .as_millis() as u64;

    // Transition: NotStarted -> Preflight
    sm.transition_to(
        cemp_structural::SolverLifecycleState::Preflight,
        start_epoch_ms,
        Some("Initiating solver preflight and readiness checks".to_string()),
    )
    .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;

    let mut runtime = create_rfem_worker_runtime(workspace, &python_exe, &worker_script)?;
    runtime
        .start_worker(RFEM_WORKER_ID)
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    // Transition: Preflight -> Submitted
    let submit_epoch_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?
        .as_millis() as u64;
    sm.transition_to(
        cemp_structural::SolverLifecycleState::Submitted,
        submit_epoch_ms,
        Some("Analysis calculation submitted to RFEM worker".to_string()),
    )
    .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    // Transition: Submitted -> Running
    let running_epoch_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?
        .as_millis() as u64;
    sm.transition_to(
        cemp_structural::SolverLifecycleState::Running,
        running_epoch_ms,
        Some("Solver calculation execution actively running".to_string()),
    )
    .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    let payload = serde_json::json!({
        "host": params.host,
        "port": params.port,
        "target_model_name": params.target_model_name,
        "calculate_all": params.calculate_all,
        "loading_ids": params.loading_ids,
        "skip_warnings": params.skip_warnings,
    });

    let outcome_result = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: format!("op-rfem-analysis-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_RFEM_ANALYSIS_RUN.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: params.client_authorization_reference.clone(),
            },
            timeout_ms: 120_000,
            payload,
        })
        .await;

    let _ = runtime
        .stop_worker(RFEM_WORKER_ID, "analysis workflow completed")
        .await;

    let finish_epoch_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?
        .as_millis() as u64;

    let outcome = match outcome_result {
        Ok(out) => out,
        Err(e) => {
            let msg = e.to_string();
            let is_timeout =
                msg.to_lowercase().contains("timeout") || msg.to_lowercase().contains("timed out");
            let target_state = if is_timeout {
                cemp_structural::SolverLifecycleState::TimedOut
            } else {
                cemp_structural::SolverLifecycleState::ConnectionLost
            };
            let _ = sm.transition_to(target_state, finish_epoch_ms, Some(msg.clone()));
            return Err(RfemWorkflowError::WorkerRuntime(format!(
                "Worker execution failed in state {:?}: {}",
                target_state, msg
            )));
        }
    };

    if outcome.state == OperationState::Succeeded {
        let raw_report: serde_json::Value = outcome.data.unwrap_or_default();
        let status = raw_report["status"]
            .as_str()
            .unwrap_or("COMPLETED")
            .to_string();
        let model_name = raw_report["model_name"].as_str().unwrap_or("").to_string();
        let succeeded = raw_report["succeeded"].as_bool().unwrap_or(true);
        let has_results = raw_report["has_results"].as_bool().unwrap_or(false);
        let message = raw_report["message"].as_str().unwrap_or("").to_string();
        let elapsed_ms = raw_report["elapsed_ms"].as_u64().unwrap_or(0);
        let core_requests_consumed =
            raw_report["core_requests_consumed"].as_u64().unwrap_or(0) as u32;
        let service_requests_consumed = raw_report["service_requests_consumed"]
            .as_u64()
            .unwrap_or(0) as u32;
        let is_fake_solver = raw_report["is_fake_solver"].as_bool().unwrap_or(false);

        let diagnostics: Vec<cemp_structural::SolverDiagnostic> =
            serde_json::from_value(raw_report["diagnostics"].clone()).unwrap_or_default();

        let final_state = if !succeeded {
            cemp_structural::SolverLifecycleState::Failed
        } else if !has_results {
            cemp_structural::SolverLifecycleState::ResultsUnavailable
        } else {
            cemp_structural::SolverLifecycleState::Completed
        };

        let _ = sm.transition_to(final_state, finish_epoch_ms, Some(message.clone()));

        Ok(RfemAnalysisRunReport {
            status,
            lifecycle_state: final_state,
            model_name,
            succeeded,
            has_results,
            message,
            diagnostics,
            lifecycle_history: sm.history().to_vec(),
            elapsed_ms,
            core_requests_consumed,
            service_requests_consumed,
            is_fake_solver,
        })
    } else {
        let err_obj = outcome.error.unwrap_or_else(|| {
            cemp_adapter_api::StructuredWorkerError::new(
                "ERR_OPERATION_FAILED",
                "analysis execution failed without error details",
            )
        });
        let code = err_obj.code;
        let message = err_obj.message;
        let is_timeout = code.contains("TIMEOUT") || message.to_lowercase().contains("timed out");
        let target_state = if is_timeout {
            cemp_structural::SolverLifecycleState::TimedOut
        } else {
            cemp_structural::SolverLifecycleState::Failed
        };
        let _ = sm.transition_to(target_state, finish_epoch_ms, Some(message.clone()));

        let mut diagnostics = Vec::new();
        if let Some(details) = err_obj.details {
            if let Ok(diag_list) =
                serde_json::from_value::<Vec<cemp_structural::SolverDiagnostic>>(details.clone())
            {
                diagnostics = diag_list;
            } else if let Some(diag_val) = details.get("diagnostics") {
                if let Ok(diag_list) = serde_json::from_value::<
                    Vec<cemp_structural::SolverDiagnostic>,
                >(diag_val.clone())
                {
                    diagnostics = diag_list;
                }
            }
        }

        Ok(RfemAnalysisRunReport {
            status: if is_timeout {
                "TIMED_OUT".to_string()
            } else {
                "FAILED".to_string()
            },
            lifecycle_state: target_state,
            model_name: params.target_model_name.clone().unwrap_or_default(),
            succeeded: false,
            has_results: false,
            message: message.clone(),
            diagnostics,
            lifecycle_history: sm.history().to_vec(),
            elapsed_ms: finish_epoch_ms.saturating_sub(start_epoch_ms),
            core_requests_consumed: 0,
            service_requests_consumed: 0,
            is_fake_solver: true,
        })
    }
}
