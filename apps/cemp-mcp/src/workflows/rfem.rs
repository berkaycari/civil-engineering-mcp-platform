//! RFEM 6 API Connectivity & Workflows (M6.1 - M6.4).

use crate::workers::audit::{WorkerAuditLog, DEFAULT_MAX_AUDIT_EVENTS};
use crate::workers::registry::WorkerRegistry;
pub use crate::workers::rfem::{
    canonicalize_loading_filter, compute_canonical_analysis_plan_hash,
    compute_canonical_export_plan_hash, compute_canonical_results_plan_hash,
    default_results_output_path, locate_rfem_python_exe, locate_rfem_worker_script,
    register_rfem_worker, validate_rfem_endpoint, AnalysisOperationLedger, ApprovalLedger,
    RfemAnalysisApprovalToken, RfemAnalysisPreviewParams, RfemAnalysisPreviewReport,
    RfemAnalysisReconcileParams, RfemAnalysisReconciliationReport, RfemAnalysisRunParams,
    RfemAnalysisRunReport, RfemApplicationInfoParams, RfemApplicationInfoReport,
    RfemDynamicResultsExtractParams, RfemDynamicResultsExtractReport, RfemExportApplyParams,
    RfemExportApplyReport, RfemExportApprovalToken, RfemExportPreviewParams,
    RfemExportPreviewReport, RfemHealthParams, RfemHealthReport, RfemInspectModelParams,
    RfemInspectModelReport, RfemModelApplyParams, RfemModelApplyReport, RfemModelApprovalToken,
    RfemModelPreviewParams, RfemModelPreviewReport, RfemResultsApprovalToken,
    RfemResultsExtractParams, RfemResultsExtractReport, RfemResultsPreviewParams,
    RfemResultsPreviewReport, RfemVerificationReport, CAP_RFEM_ANALYSIS_RECONCILE,
    CAP_RFEM_ANALYSIS_RUN, CAP_RFEM_APPLICATION_INFO, CAP_RFEM_DYNAMIC_RESULTS_EXTRACT,
    CAP_RFEM_HEALTH, CAP_RFEM_MODEL_EXPORT, CAP_RFEM_MODEL_INSPECT, CAP_RFEM_MODEL_MUTATE,
    CAP_RFEM_RESULTS_EXTRACT, CAP_RFEM_RESULTS_PREVIEW, RFEM_WORKER_ID,
};
use crate::workers::runtime::{
    acquire_scoped_runtime, PersistentWorkerSlot, ScopedWorkerRuntime, WorkerExecutionRequest,
    WorkerRuntime,
};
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

    let mut registry = WorkerRegistry::new(
        trusted_roots,
        working_roots,
        WorkerAuditLog::new(DEFAULT_MAX_AUDIT_EVENTS),
    )
    .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    register_rfem_worker(&mut registry, python_exe, worker_script, workspace)
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    Ok(WorkerRuntime::new(registry, Some(workspace.to_path_buf())))
}

async fn acquire_rfem_runtime<'a>(
    workspace: &Path,
    python_exe: &Path,
    worker_script: &Path,
    slot: Option<&'a PersistentWorkerSlot>,
) -> Result<ScopedWorkerRuntime<'a>, RfemWorkflowError> {
    let fingerprint = vec![
        workspace.to_path_buf(),
        python_exe.to_path_buf(),
        worker_script.to_path_buf(),
    ];
    acquire_scoped_runtime(
        slot,
        RFEM_WORKER_ID,
        fingerprint,
        || create_rfem_worker_runtime(workspace, python_exe, worker_script),
        RfemWorkflowError::WorkerRuntime,
    )
    .await
}

/// Orchestrates the `cemp_rfem_health` workflow.
pub async fn get_rfem_health_workflow(
    workspace: &Path,
    params: &RfemHealthParams,
) -> Result<RfemHealthReport, RfemWorkflowError> {
    get_rfem_health_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_rfem_health` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn get_rfem_health_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &RfemHealthParams,
) -> Result<RfemHealthReport, RfemWorkflowError> {
    get_rfem_health_workflow_inner(workspace, Some(slot), params).await
}

async fn get_rfem_health_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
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
            compatibility: None,
            capabilities: None,
        });
    }

    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;

    let mut runtime = acquire_rfem_runtime(workspace, &python_exe, &worker_script, slot).await?;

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

    runtime
        .finish_ephemeral(RFEM_WORKER_ID, "workflow completed")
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
    get_rfem_application_info_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_rfem_application_info` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn get_rfem_application_info_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &RfemApplicationInfoParams,
) -> Result<RfemApplicationInfoReport, RfemWorkflowError> {
    get_rfem_application_info_workflow_inner(workspace, Some(slot), params).await
}

async fn get_rfem_application_info_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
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

    let mut runtime = acquire_rfem_runtime(workspace, &python_exe, &worker_script, slot).await?;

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

    runtime
        .finish_ephemeral(RFEM_WORKER_ID, "workflow completed")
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
    inspect_rfem_model_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_rfem_inspect_model` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn inspect_rfem_model_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &RfemInspectModelParams,
) -> Result<RfemInspectModelReport, RfemWorkflowError> {
    inspect_rfem_model_workflow_inner(workspace, Some(slot), params).await
}

async fn inspect_rfem_model_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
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

    let mut runtime = acquire_rfem_runtime(workspace, &python_exe, &worker_script, slot).await?;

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

    runtime
        .finish_ephemeral(RFEM_WORKER_ID, "workflow completed")
        .await;

    if outcome.state == OperationState::Succeeded {
        let model: cemp_structural::ExtendedStructuralModel =
            serde_json::from_value(outcome.data.unwrap_or_default())
                .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;

        let extended_summary = model.summary();
        let summary = extended_summary.base.clone();
        let validation_res = model.validate();
        let validation_passed = validation_res.is_ok();
        let diagnostics = match validation_res {
            Ok(()) => Vec::new(),
            Err(e) => vec![e.to_string()],
        };

        Ok(RfemInspectModelReport {
            model,
            summary,
            extended_summary: Some(extended_summary),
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

fn resolve_rfem_input_model(
    workspace: &Path,
    inline_model: Option<&cemp_structural::ExtendedStructuralModel>,
    model_file: Option<&str>,
) -> Result<cemp_structural::ExtendedStructuralModel, RfemWorkflowError> {
    let model = match (
        inline_model,
        model_file.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(model), None) => Ok(model.clone()),
        (None, Some(rel_path)) => {
            let norm_rel = cemp_project::manifest::normalize_rel_path_str(rel_path)
                .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
            let safe_path =
                cemp_project::manifest::resolve_safe_workspace_path(workspace, &norm_rel)
                    .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
            if !safe_path.is_file() {
                return Err(RfemWorkflowError::ModelValidation(format!(
                    "model_file '{norm_rel}' does not exist or is not a file"
                )));
            }
            let bytes = std::fs::read(&safe_path).map_err(|e| {
                RfemWorkflowError::ModelValidation(format!(
                    "Failed to read model_file '{norm_rel}': {e}"
                ))
            })?;
            serde_json::from_slice::<cemp_structural::ExtendedStructuralModel>(&bytes).map_err(
                |e| {
                    RfemWorkflowError::Serialization(format!(
                        "Invalid model_file '{norm_rel}': {e}"
                    ))
                },
            )
        }
        (Some(_), Some(_)) => Err(RfemWorkflowError::ModelValidation(
            "Provide either inline `model` or `model_file`, not both".to_string(),
        )),
        (None, None) => Err(RfemWorkflowError::ModelValidation(
            "Either inline `model` or workspace `model_file` is required".to_string(),
        )),
    }?;
    if !model.rigid_body_node_groups.is_empty() {
        return Err(RfemWorkflowError::ModelValidation(
            "RFEM export does not support rigid body node groups".into(),
        ));
    }
    Ok(model)
}

fn estimate_extended_core_requests(model: &cemp_structural::ExtendedStructuralModel) -> u32 {
    let base = &model.base;
    let flags = [
        !base.nodes.is_empty(),
        !base.lines.is_empty(),
        !base.members.is_empty(),
        !base.materials.is_empty(),
        !base.cross_sections.is_empty(),
        !base.nodal_supports.is_empty(),
        !base.member_hinges.is_empty(),
        !base.static_analysis_settings.is_empty(),
        !base.load_cases.is_empty(),
        !base.load_combinations.is_empty(),
        !base.nodal_forces.is_empty() || !base.nodal_moments.is_empty(),
        !base.member_loads.is_empty(),
        !model.orthotropic_materials.is_empty(),
        !model.surface_thicknesses.is_empty(),
        !model.surfaces.is_empty(),
        !model.line_supports.is_empty(),
        !model.semi_rigid_joints.is_empty(),
        !model.nodal_masses.is_empty(),
        !model.load_to_mass_conversions.is_empty(),
        !model.damping_definitions.is_empty(),
        !model.modal_analysis_settings.is_empty(),
        !model.accelerograms.is_empty(),
        !model.time_history_analysis_settings.is_empty(),
        !model.time_history_cases.is_empty(),
        !model.surface_loads.is_empty(),
        !model.line_loads.is_empty(),
        !model.temperature_loads.is_empty(),
        !model.stability_analysis_settings.is_empty(),
        !model.response_spectra.is_empty(),
        !model.spectral_analysis_settings.is_empty(),
    ];
    let categories_to_read = flags.into_iter().filter(|b| *b).count() as u32;
    3 + categories_to_read
}

/// Orchestrates the `cemp_rfem_model_preview` workflow.
pub fn preview_rfem_model_workflow(
    workspace: &Path,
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

    let model = resolve_rfem_input_model(
        workspace,
        params.model.as_ref(),
        params.model_file.as_deref(),
    )?;

    // 1. Strict structural model validation (auto-handles pure 1D and extended/dynamic)
    let validation_res = model.validate();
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

    let extended_summary = model.summary();
    let summary = extended_summary.base.clone();
    let project_id = params.project_id.as_deref().unwrap_or("DEFAULT").trim();
    let revision = params.revision.as_deref().unwrap_or("1").trim();
    let endpoint = format!(
        "{}:{}",
        params.host.as_deref().unwrap_or("127.0.0.1"),
        params.port.unwrap_or(9000)
    );

    // 2. Canonical plan hash computation over the entire structural model
    let plan_canonical = serde_json::to_string(&model)
        .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;
    let plan_hash = format!("{:x}", sha2::Sha256::digest(plan_canonical.as_bytes()));

    // 3. Dynamic Core request estimation based on entity categories to read back
    let estimated_core_requests = estimate_extended_core_requests(&model);

    // Quota guard: reject plans that exceed safe request budget (up to 31 categories + 3 setup calls <= 40)
    const MAX_CORE_REQUEST_BUDGET: u32 = 40;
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
        extended_summary: Some(extended_summary),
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
    apply_rfem_model_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_model_apply` / `cemp_rfem_model_apply` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn apply_rfem_model_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &RfemModelApplyParams,
) -> Result<RfemModelApplyReport, RfemWorkflowError> {
    apply_rfem_model_workflow_inner(workspace, Some(slot), params).await
}

async fn apply_rfem_model_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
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

    // 2. Resolve and validate structural model (supports inline or multi-MB workspace model_file)
    let model = resolve_rfem_input_model(
        workspace,
        params.model.as_ref(),
        params.model_file.as_deref(),
    )?;
    model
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
    let plan_canonical = serde_json::to_string(&model)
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

    // 5. Start worker and dispatch mutation operation (WorkerRuntime auto-offloads >512KiB via H2 file-ref IPC)
    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;

    let mut runtime = acquire_rfem_runtime(workspace, &python_exe, &worker_script, slot).await?;

    let payload = serde_json::json!({
        "host": params.host.as_deref().unwrap_or("127.0.0.1"),
        "port": params.port.unwrap_or(9000),
        "target_model_name": target_name,
        "plan": model,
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

    runtime
        .finish_ephemeral(RFEM_WORKER_ID, "workflow completed")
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

        let extended_summary = model.summary();
        let summary = extended_summary.base.clone();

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
            extended_summary: Some(extended_summary),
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
            poisson_ratio: cemp_units::PoissonRatio::from_valid_unchecked(0.3),
            unit_weight: SpecificWeight::newton_per_cubic_meter(78500.0),
            density: Some(Density::kilogram_per_cubic_meter(7850.0)),
            thermal_expansion_coefficient: Some(cemp_units::ThermalExpansion::per_kelvin(1.2e-5)),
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
            axial_x: cemp_structural::TranslationalDofBehavior::Fixed,
            shear_y: cemp_structural::TranslationalDofBehavior::Fixed,
            shear_z: cemp_structural::TranslationalDofBehavior::Fixed,
            torsion_x: cemp_structural::RotationalDofBehavior::Fixed,
            bending_y: cemp_structural::RotationalDofBehavior::Free,
            bending_z: cemp_structural::RotationalDofBehavior::Free,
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
                rotation_angle_rad: cemp_units::AngleRad::new(0.0),
                comment: None,
            },
            StructuralMember {
                id: 2,
                line_id: 2,
                member_type: MemberType::Beam,
                section_id: 1,
                start_hinge_id: Some(1),
                end_hinge_id: Some(1),
                rotation_angle_rad: cemp_units::AngleRad::new(0.0),
                comment: None,
            },
            StructuralMember {
                id: 3,
                line_id: 3,
                member_type: MemberType::Column,
                section_id: 1,
                start_hinge_id: None,
                end_hinge_id: None,
                rotation_angle_rad: cemp_units::AngleRad::new(0.0),
                comment: None,
            },
        ],
        nodal_supports: vec![
            StructuralNodalSupport {
                id: 1,
                node_ids: vec![1],
                translation_x: cemp_structural::TranslationalDofBehavior::Fixed,
                translation_y: cemp_structural::TranslationalDofBehavior::Fixed,
                translation_z: cemp_structural::TranslationalDofBehavior::Fixed,
                rotation_x: cemp_structural::RotationalDofBehavior::Fixed,
                rotation_y: cemp_structural::RotationalDofBehavior::Fixed,
                rotation_z: cemp_structural::RotationalDofBehavior::Fixed,
                comment: None,
            },
            StructuralNodalSupport {
                id: 2,
                node_ids: vec![4],
                translation_x: cemp_structural::TranslationalDofBehavior::Fixed,
                translation_y: cemp_structural::TranslationalDofBehavior::Fixed,
                translation_z: cemp_structural::TranslationalDofBehavior::Fixed,
                rotation_x: cemp_structural::RotationalDofBehavior::Free,
                rotation_y: cemp_structural::RotationalDofBehavior::Free,
                rotation_z: cemp_structural::RotationalDofBehavior::Free,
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
                    cemp_units::FiniteFactor::from_finite_unchecked(0.0),
                    cemp_units::FiniteFactor::from_finite_unchecked(0.0),
                    cemp_units::FiniteFactor::from_finite_unchecked(-1.0),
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
                    cemp_units::FiniteFactor::from_finite_unchecked(0.0),
                    cemp_units::FiniteFactor::from_finite_unchecked(0.0),
                    cemp_units::FiniteFactor::from_finite_unchecked(0.0),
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
                    factor: cemp_units::FiniteFactor::from_finite_unchecked(1.35),
                },
                LoadCombinationItem {
                    load_case_id: 2,
                    factor: cemp_units::FiniteFactor::from_finite_unchecked(1.5),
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

/// Generates a non-mutating preview and plan-bound HMAC approval token for RFEM solver analysis (M6.4).
///
/// Consumes 0 Core/Service API requests and does not modify or solve any RFEM model.
pub fn preview_rfem_analysis_workflow(
    _workspace: &Path,
    params: &RfemAnalysisPreviewParams,
) -> Result<RfemAnalysisPreviewReport, RfemWorkflowError> {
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
            "target_model_name cannot be empty or whitespace for analysis preview".to_string(),
        ));
    }

    if !params.calculate_all && params.loading_ids.is_empty() {
        return Err(RfemWorkflowError::ModelValidation(
            "calculate_all=false requires non-empty loading_ids".to_string(),
        ));
    }

    let project_id = params.project_id.as_deref().unwrap_or("DEFAULT").trim();
    let revision = params.revision.as_deref().unwrap_or("1").trim();
    let host = params.host.as_deref().unwrap_or("127.0.0.1");
    let port = params.port.unwrap_or(9000);
    let endpoint = format!("{host}:{port}");
    let expected_model_id = params
        .expected_model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());

    let analysis_plan_hash = compute_canonical_analysis_plan_hash(
        target_name,
        expected_model_id.as_deref(),
        params.calculate_all,
        &params.loading_ids,
        params.skip_warnings,
        project_id,
        revision,
        &endpoint,
    )
    .map_err(RfemWorkflowError::Serialization)?;

    let estimated_core_requests = 1u32;
    let estimated_service_requests = 4u32;

    let approval_token = RfemAnalysisApprovalToken::generate(
        &analysis_plan_hash,
        target_name,
        expected_model_id.as_deref(),
        params.calculate_all,
        &params.loading_ids,
        params.skip_warnings,
        project_id,
        revision,
        &endpoint,
        estimated_core_requests,
        900,
    )
    .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    let mut sorted_loadings = params.loading_ids.clone();
    sorted_loadings.sort_unstable();

    Ok(RfemAnalysisPreviewReport {
        status: "ANALYSIS_PREVIEW_READY".to_string(),
        target_model_name: target_name.to_string(),
        expected_model_id,
        calculate_all: params.calculate_all,
        loading_ids: sorted_loadings,
        skip_warnings: params.skip_warnings,
        project_id: project_id.to_string(),
        revision: revision.to_string(),
        estimated_core_requests,
        estimated_service_requests,
        validation_passed: true,
        diagnostics: Vec::new(),
        analysis_plan_hash,
        approval_token,
    })
}

/// Builds the canonical operator confirmation phrase for live solver execution.
/// Phrase format: `ANALYZE <TARGET_MODEL_NAME> <GUID_PREFIX> <HASH_PREFIX>` (8-char prefixes).
pub fn build_analysis_confirmation_phrase(
    target_model_name: &str,
    expected_model_id: Option<&str>,
    analysis_plan_hash: &str,
) -> String {
    let guid_prefix = expected_model_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|g| &g[..g.len().min(8)])
        .unwrap_or("ANYGUID");
    let hash_prefix = &analysis_plan_hash[..analysis_plan_hash.len().min(8)];
    format!(
        "ANALYZE {} {} {}",
        target_model_name.trim(),
        guid_prefix,
        hash_prefix
    )
}

/// Verifies whether the operator's input matches the canonical live analysis confirmation phrase.
pub fn verify_analysis_confirmation_phrase(
    target_model_name: &str,
    expected_model_id: Option<&str>,
    analysis_plan_hash: &str,
    input: &str,
) -> bool {
    let expected = build_analysis_confirmation_phrase(
        target_model_name,
        expected_model_id,
        analysis_plan_hash,
    );
    input.trim() == expected
}

/// Builds clean operator-facing JSON details from an analysis preview report.
pub fn build_harness_analysis_preview_details(
    preview: &RfemAnalysisPreviewReport,
) -> serde_json::Value {
    let guid_arg = preview
        .expected_model_id
        .as_deref()
        .map(|g| format!(" --expected-model-id {g}"))
        .unwrap_or_default();
    serde_json::json!({
        "status": preview.status,
        "target_model_name": preview.target_model_name,
        "expected_model_id": preview.expected_model_id,
        "project_id": preview.project_id,
        "revision": preview.revision,
        "analysis_plan_hash": preview.analysis_plan_hash,
        "calculate_all": preview.calculate_all,
        "loading_ids": preview.loading_ids,
        "skip_warnings": preview.skip_warnings,
        "estimated_core_requests": preview.estimated_core_requests,
        "estimated_service_requests": preview.estimated_service_requests,
        "confirmation_phrase": build_analysis_confirmation_phrase(
            &preview.target_model_name,
            preview.expected_model_id.as_deref(),
            &preview.analysis_plan_hash,
        ),
        "analyze_command": format!(
            "cargo run -p cemp-mcp --bin cemp-rfem-harness -- --analyze-live --target-model-name {}{} --expected-plan-hash {}",
            preview.target_model_name, guid_arg, preview.analysis_plan_hash
        ),
        "synchronous_rpc_note": "dlubal.api.rfem Application.calculate_all()/calculate_specific() execute synchronously over gRPC without intermediate progress callbacks.",
    })
}

/// Classifies the analysis workflow result into a truthful status string and harness exit code.
pub fn classify_analysis_outcome(
    result: &Result<RfemAnalysisRunReport, RfemWorkflowError>,
) -> (&'static str, i32) {
    match result {
        Ok(report) => match report.lifecycle_state {
            cemp_structural::SolverLifecycleState::Completed => ("COMPLETED", 0),
            cemp_structural::SolverLifecycleState::ResultsUnavailable => ("RESULTS_UNAVAILABLE", 7),
            cemp_structural::SolverLifecycleState::TimedOut
            | cemp_structural::SolverLifecycleState::ConnectionLost
            | cemp_structural::SolverLifecycleState::ReconciliationRequired => {
                ("RECONCILIATION_REQUIRED", 8)
            }
            cemp_structural::SolverLifecycleState::Failed => ("FAILED", 9),
            cemp_structural::SolverLifecycleState::Cancelled => ("CANCELLED", 9),
            _ => ("FAILED", 1),
        },
        Err(RfemWorkflowError::OperationFailed { code, .. })
            if code == "ERR_UNRESOLVED_ANALYSIS_OPERATION" || code.contains("RECONCILIATION") =>
        {
            ("RECONCILIATION_REQUIRED", 8)
        }
        Err(_) => ("WORKFLOW_FAILED", 1),
    }
}

fn current_epoch_ms() -> Result<u64, RfemWorkflowError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .map_err(|e| RfemWorkflowError::WorkerRuntime(format!("System time error: {e}")))
}

#[allow(clippy::too_many_arguments)]
fn build_telemetry_report_from_reconcile_value(
    raw: &serde_json::Value,
    default_model_name: Option<String>,
    default_model_id: Option<String>,
    default_has_results_before: Option<bool>,
    env_mock_mode: bool,
    operation_id: Option<String>,
    correlation_id: Option<String>,
    unresolved_ledger_cleared: bool,
) -> RfemAnalysisReconciliationReport {
    let execution_mode = raw["execution_mode"]
        .as_str()
        .unwrap_or(if env_mock_mode { "mock" } else { "live" })
        .to_string();
    let is_fake_solver = raw["is_fake_solver"]
        .as_bool()
        .unwrap_or(execution_mode == "mock");

    RfemAnalysisReconciliationReport {
        status: raw["status"]
            .as_str()
            .unwrap_or("RECONCILIATION_REQUIRED")
            .to_string(),
        reachable: raw["reachable"].as_bool().unwrap_or(false),
        model_found: raw["model_found"].as_bool().unwrap_or(false),
        model_name: raw["model_name"]
            .as_str()
            .map(ToString::to_string)
            .or(default_model_name),
        rfem_model_id: raw["rfem_model_id"]
            .as_str()
            .map(ToString::to_string)
            .or(default_model_id),
        has_results_before: raw["has_results_before"]
            .as_bool()
            .or(default_has_results_before),
        has_results: raw["has_results"].as_bool(),
        reconciled_outcome: raw["reconciled_outcome"]
            .as_str()
            .unwrap_or("UNRESOLVED_RECONCILIATION_REQUIRED")
            .to_string(),
        reconciliation_notes: serde_json::from_value(raw["reconciliation_notes"].clone())
            .unwrap_or_default(),
        warnings: serde_json::from_value(raw["warnings"].clone()).unwrap_or_default(),
        execution_mode,
        is_fake_solver,
        core_requests_consumed: raw["core_requests_consumed"].as_u64().unwrap_or(0) as u32,
        core_requests_attempted: raw["core_requests_attempted"].as_u64().unwrap_or(0) as u32,
        core_requests_failed: raw["core_requests_failed"].as_u64().unwrap_or(0) as u32,
        service_requests_consumed: raw["service_requests_consumed"].as_u64().unwrap_or(0) as u32,
        service_requests_attempted: raw["service_requests_attempted"].as_u64().unwrap_or(0) as u32,
        service_requests_failed: raw["service_requests_failed"].as_u64().unwrap_or(0) as u32,
        dlubal_subscription_requests_before: raw["dlubal_subscription_requests_before"].as_i64(),
        dlubal_subscription_requests_after: raw["dlubal_subscription_requests_after"].as_i64(),
        dlubal_subscription_counter_delta: raw["dlubal_subscription_counter_delta"].as_i64(),
        operation_id,
        correlation_id,
        unresolved_ledger_cleared,
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_reconcile_worker_call(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    host: Option<&str>,
    port: Option<u16>,
    target_model_name: Option<&str>,
    expected_model_id: Option<&str>,
    has_results_before: Option<bool>,
    operation_id: Option<String>,
    correlation_id: Option<String>,
    clear_unresolved_if_verified: bool,
) -> RfemAnalysisReconciliationReport {
    let env_mock_mode = std::env::var("CEMP_TEST_MOCK_SOLVER").ok().as_deref() == Some("1");
    let execution_mode = if env_mock_mode { "mock" } else { "live" }.to_string();

    let Some(python_exe) = locate_rfem_python_exe() else {
        return RfemAnalysisReconciliationReport {
            status: "RECONCILIATION_REQUIRED".to_string(),
            reachable: false,
            model_found: false,
            model_name: target_model_name.map(ToString::to_string),
            rfem_model_id: expected_model_id.map(ToString::to_string),
            has_results_before,
            has_results: None,
            reconciled_outcome: "RECONCILE_UNAVAILABLE_PYTHON_MISSING".to_string(),
            reconciliation_notes: vec![
                "RFEM Python executable not found during reconciliation.".to_string()
            ],
            warnings: Vec::new(),
            execution_mode,
            is_fake_solver: env_mock_mode,
            core_requests_consumed: 0,
            core_requests_attempted: 0,
            core_requests_failed: 0,
            service_requests_consumed: 0,
            service_requests_attempted: 0,
            service_requests_failed: 0,
            dlubal_subscription_requests_before: None,
            dlubal_subscription_requests_after: None,
            dlubal_subscription_counter_delta: None,
            operation_id,
            correlation_id,
            unresolved_ledger_cleared: false,
        };
    };

    let Some(worker_script) = locate_rfem_worker_script() else {
        return RfemAnalysisReconciliationReport {
            status: "RECONCILIATION_REQUIRED".to_string(),
            reachable: false,
            model_found: false,
            model_name: target_model_name.map(ToString::to_string),
            rfem_model_id: expected_model_id.map(ToString::to_string),
            has_results_before,
            has_results: None,
            reconciled_outcome: "RECONCILE_UNAVAILABLE_SCRIPT_MISSING".to_string(),
            reconciliation_notes: vec![
                "RFEM worker script not found during reconciliation.".to_string()
            ],
            warnings: Vec::new(),
            execution_mode,
            is_fake_solver: env_mock_mode,
            core_requests_consumed: 0,
            core_requests_attempted: 0,
            core_requests_failed: 0,
            service_requests_consumed: 0,
            service_requests_attempted: 0,
            service_requests_failed: 0,
            dlubal_subscription_requests_before: None,
            dlubal_subscription_requests_after: None,
            dlubal_subscription_counter_delta: None,
            operation_id,
            correlation_id,
            unresolved_ledger_cleared: false,
        };
    };

    let persistent_reconcile_required = match slot {
        Some(persistent) => {
            persistent
                .inspect(|opt_rt| {
                    opt_rt
                        .and_then(|rt| rt.worker_snapshot(RFEM_WORKER_ID).ok())
                        .is_some_and(|snap| snap.unreconciled_operation_id.is_some())
                })
                .await
        }
        None => false,
    };
    let active_slot = if persistent_reconcile_required {
        None
    } else {
        slot
    };

    let mut runtime =
        match acquire_rfem_runtime(workspace, &python_exe, &worker_script, active_slot).await {
            Ok(rt) => rt,
            Err(e) => {
                return RfemAnalysisReconciliationReport {
                    status: "RECONCILIATION_REQUIRED".to_string(),
                    reachable: false,
                    model_found: false,
                    model_name: target_model_name.map(ToString::to_string),
                    rfem_model_id: expected_model_id.map(ToString::to_string),
                    has_results_before,
                    has_results: None,
                    reconciled_outcome: "RECONCILE_WORKER_START_FAILED".to_string(),
                    reconciliation_notes: vec![e.to_string()],
                    warnings: Vec::new(),
                    execution_mode,
                    is_fake_solver: env_mock_mode,
                    core_requests_consumed: 0,
                    core_requests_attempted: 0,
                    core_requests_failed: 0,
                    service_requests_consumed: 0,
                    service_requests_attempted: 0,
                    service_requests_failed: 0,
                    dlubal_subscription_requests_before: None,
                    dlubal_subscription_requests_after: None,
                    dlubal_subscription_counter_delta: None,
                    operation_id,
                    correlation_id,
                    unresolved_ledger_cleared: false,
                };
            }
        };

    let op_id = operation_id
        .clone()
        .unwrap_or_else(|| format!("op-rfem-reconcile-{}", uuid::Uuid::new_v4()));
    let ctx = OperationContext::default();

    let payload = serde_json::json!({
        "host": host,
        "port": port,
        "target_model_name": target_model_name,
        "expected_model_id": expected_model_id,
        "has_results_before": has_results_before,
    });

    let outcome_res = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: op_id.clone(),
            capability_id: CAP_RFEM_ANALYSIS_RECONCILE.to_string(),
            operation_context: ctx,
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: Some("read-only-reconciliation".to_string()),
            },
            timeout_ms: 30_000,
            payload,
        })
        .await;

    runtime
        .finish_ephemeral(RFEM_WORKER_ID, "reconciliation completed")
        .await;

    let result_report = match outcome_res {
        Ok(out) if out.state == OperationState::Succeeded => {
            let raw = out.data.unwrap_or_default();
            let can_clear = clear_unresolved_if_verified
                && raw["reachable"].as_bool().unwrap_or(false)
                && raw["model_found"].as_bool().unwrap_or(false)
                && raw["has_results"].as_bool().is_some();
            let cleared = if can_clear {
                AnalysisOperationLedger::resolve_unresolved_operation(
                    workspace,
                    target_model_name,
                    expected_model_id,
                    &format!(
                        "Cleared after read-only reconciliation: outcome={}, has_results={:?}",
                        raw["reconciled_outcome"].as_str().unwrap_or("unknown"),
                        raw["has_results"].as_bool()
                    ),
                )
                .unwrap_or(false)
            } else {
                false
            };

            build_telemetry_report_from_reconcile_value(
                &raw,
                target_model_name.map(ToString::to_string),
                expected_model_id.map(ToString::to_string),
                has_results_before,
                env_mock_mode,
                Some(op_id),
                correlation_id,
                cleared,
            )
        }
        Ok(out) => {
            let msg = out
                .error
                .map(|e| format!("{}: {}", e.code, e.message))
                .unwrap_or_else(|| "Reconciliation worker call failed".to_string());
            RfemAnalysisReconciliationReport {
                status: "RECONCILIATION_REQUIRED".to_string(),
                reachable: false,
                model_found: false,
                model_name: target_model_name.map(ToString::to_string),
                rfem_model_id: expected_model_id.map(ToString::to_string),
                has_results_before,
                has_results: None,
                reconciled_outcome: "RECONCILE_FAILED".to_string(),
                reconciliation_notes: vec![msg],
                warnings: Vec::new(),
                execution_mode,
                is_fake_solver: env_mock_mode,
                core_requests_consumed: 0,
                core_requests_attempted: 0,
                core_requests_failed: 0,
                service_requests_consumed: 0,
                service_requests_attempted: 0,
                service_requests_failed: 0,
                dlubal_subscription_requests_before: None,
                dlubal_subscription_requests_after: None,
                dlubal_subscription_counter_delta: None,
                operation_id: Some(op_id),
                correlation_id,
                unresolved_ledger_cleared: false,
            }
        }
        Err(e) => RfemAnalysisReconciliationReport {
            status: "RECONCILIATION_REQUIRED".to_string(),
            reachable: false,
            model_found: false,
            model_name: target_model_name.map(ToString::to_string),
            rfem_model_id: expected_model_id.map(ToString::to_string),
            has_results_before,
            has_results: None,
            reconciled_outcome: "RECONCILE_RUNTIME_ERROR".to_string(),
            reconciliation_notes: vec![format!("Reconciliation runtime error: {e}")],
            warnings: Vec::new(),
            execution_mode,
            is_fake_solver: env_mock_mode,
            core_requests_consumed: 0,
            core_requests_attempted: 0,
            core_requests_failed: 0,
            service_requests_consumed: 0,
            service_requests_attempted: 0,
            service_requests_failed: 0,
            dlubal_subscription_requests_before: None,
            dlubal_subscription_requests_after: None,
            dlubal_subscription_counter_delta: None,
            operation_id: Some(op_id),
            correlation_id,
            unresolved_ledger_cleared: false,
        },
    };

    if persistent_reconcile_required
        && result_report.model_found
        && result_report.has_results.is_some()
    {
        if let Some(persistent) = slot {
            let resolved_state = if result_report.has_results == Some(true) {
                OperationState::Succeeded
            } else {
                OperationState::Failed
            };
            let fingerprint = vec![
                workspace.to_path_buf(),
                python_exe.clone(),
                worker_script.clone(),
            ];
            if let Ok(mut guard) = persistent
                .acquire(fingerprint, || {
                    create_rfem_worker_runtime(workspace, &python_exe, &worker_script)
                })
                .await
            {
                if let Ok(snap) = guard.worker_snapshot(RFEM_WORKER_ID) {
                    if let Some(unrec_id) = snap.unreconciled_operation_id {
                        let _ = guard.acknowledge_external_reconciliation(
                            RFEM_WORKER_ID,
                            &unrec_id,
                            resolved_state,
                            None,
                            format!(
                                "External read-only reconciliation checked RFEM state: {}",
                                result_report.reconciled_outcome
                            ),
                        );
                    }
                }
            }
        }
    }

    result_report
}

/// Orchestrates standalone read-only RFEM analysis reconciliation (0 Core quota).
pub async fn reconcile_rfem_analysis_workflow(
    workspace: &Path,
    params: &RfemAnalysisReconcileParams,
) -> Result<RfemAnalysisReconciliationReport, RfemWorkflowError> {
    reconcile_rfem_analysis_workflow_inner(workspace, None, params).await
}

/// Orchestrates standalone read-only RFEM analysis reconciliation on a persistent server-scoped
/// `WorkerRuntime` (`CORE-002`).
pub async fn reconcile_rfem_analysis_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &RfemAnalysisReconcileParams,
) -> Result<RfemAnalysisReconciliationReport, RfemWorkflowError> {
    reconcile_rfem_analysis_workflow_inner(workspace, Some(slot), params).await
}

async fn reconcile_rfem_analysis_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    params: &RfemAnalysisReconcileParams,
) -> Result<RfemAnalysisReconciliationReport, RfemWorkflowError> {
    validate_rfem_endpoint(params.host.as_deref(), params.port)
        .map_err(RfemWorkflowError::EndpointSecurity)?;

    if !cfg!(windows) {
        return Err(RfemWorkflowError::UnsupportedPlatform(
            "RFEM 6 worker requires Windows/x86_64 host platform.".to_string(),
        ));
    }

    let existing = AnalysisOperationLedger::get_record(
        workspace,
        params.target_model_name.as_deref(),
        params.expected_model_id.as_deref(),
    )
    .ok()
    .flatten();

    let op_id = existing.as_ref().map(|r| r.operation_id.clone());
    let corr_id = existing
        .as_ref()
        .map(|r| r.correlation_id.clone())
        .or_else(|| Some(format!("corr-rfem-reconcile-{}", uuid::Uuid::new_v4())));

    Ok(execute_reconcile_worker_call(
        workspace,
        slot,
        params.host.as_deref(),
        params.port,
        params.target_model_name.as_deref(),
        params.expected_model_id.as_deref(),
        params.has_results_before,
        op_id,
        corr_id,
        params.clear_unresolved_if_verified,
    )
    .await)
}

/// Orchestrates finite-element linear static analysis calculation on RFEM 6 (M6.4).
///
/// Enforces:
/// - Explicit human approval (`approved: true`) AND plan-bound HMAC `RfemAnalysisApprovalToken`
///   with single-use `ApprovalLedger` nonce replay protection.
/// - Duplicate-submission guard via `AnalysisOperationLedger` (blocks retries while unresolved).
/// - Strict `SolverLifecycleStateMachine` progression and error propagation (no ignored transitions).
/// - Truthful `is_fake_solver` reporting across all success, error, timeout, and reconciliation paths.
/// - Read-only reconciliation (`rfem.analysis.reconcile`) on timeout or connection loss without auto-retrying calculation.
pub async fn run_rfem_analysis_workflow(
    workspace: &Path,
    params: &RfemAnalysisRunParams,
) -> Result<RfemAnalysisRunReport, RfemWorkflowError> {
    run_rfem_analysis_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_rfem_analysis_run` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn run_rfem_analysis_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &RfemAnalysisRunParams,
) -> Result<RfemAnalysisRunReport, RfemWorkflowError> {
    run_rfem_analysis_workflow_inner(workspace, Some(slot), params).await
}

async fn run_rfem_analysis_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    params: &RfemAnalysisRunParams,
) -> Result<RfemAnalysisRunReport, RfemWorkflowError> {
    // Capture baseline execution mode early so no error path ever invents is_fake_solver=true for live failures
    let env_mock_mode = std::env::var("CEMP_TEST_MOCK_SOLVER").ok().as_deref() == Some("1");
    let baseline_execution_mode = if env_mock_mode { "mock" } else { "live" };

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

    let target_name_opt = params
        .target_model_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let expected_guid_opt = params
        .expected_model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());

    if target_name_opt.is_none()
        && expected_guid_opt.is_none()
        && !params.allow_active_model_fallback
    {
        return Err(RfemWorkflowError::ModelValidation(
            "target_model_name or expected_model_id is required unless allow_active_model_fallback=true"
                .to_string(),
        ));
    }

    if !params.calculate_all && params.loading_ids.is_empty() {
        return Err(RfemWorkflowError::ModelValidation(
            "calculate_all=false requires non-empty loading_ids".to_string(),
        ));
    }

    let target_name_for_hash = target_name_opt.unwrap_or("active_model");
    let project_id = params.project_id.as_deref().unwrap_or("DEFAULT").trim();
    let revision = params.revision.as_deref().unwrap_or("1").trim();
    let host_str = params.host.as_deref().unwrap_or("127.0.0.1");
    let port_val = params.port.unwrap_or(9000);
    let endpoint = format!("{host_str}:{port_val}");

    let analysis_plan_hash = compute_canonical_analysis_plan_hash(
        target_name_for_hash,
        expected_guid_opt.as_deref(),
        params.calculate_all,
        &params.loading_ids,
        params.skip_warnings,
        project_id,
        revision,
        &endpoint,
    )
    .map_err(RfemWorkflowError::Serialization)?;

    // 2. Plan-bound HMAC approval token verification + single-use nonce consumption
    let token = params.approval_token.as_ref().ok_or_else(|| {
        RfemWorkflowError::InvalidApprovalToken(
            "Plan-bound RfemAnalysisApprovalToken is required; arbitrary `approved: true` without preview token is rejected."
                .to_string(),
        )
    })?;

    token
        .verify(
            &analysis_plan_hash,
            target_name_for_hash,
            expected_guid_opt.as_deref(),
            params.calculate_all,
            &params.loading_ids,
            params.skip_warnings,
            project_id,
            revision,
            &endpoint,
        )
        .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    ApprovalLedger::consume_nonce(Some(workspace), &token.nonce)
        .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    // 3. Operation & correlation IDs + duplicate/unresolved submission guard
    let operation_id = format!("op-rfem-analysis-{}", uuid::Uuid::new_v4());
    let correlation_id = format!("corr-rfem-analysis-{}", uuid::Uuid::new_v4());

    AnalysisOperationLedger::begin_operation(
        workspace,
        target_name_for_hash,
        expected_guid_opt.as_deref(),
        &operation_id,
        &correlation_id,
        &analysis_plan_hash,
    )
    .map_err(|msg| RfemWorkflowError::OperationFailed {
        code: "ERR_UNRESOLVED_ANALYSIS_OPERATION".to_string(),
        message: msg,
    })?;

    // Helper closure to cleanly release ledger when preflight fails before worker dispatch
    let release_preflight_failure = |reason: &str| {
        let _ = AnalysisOperationLedger::finish_operation(
            workspace,
            target_name_for_hash,
            expected_guid_opt.as_deref(),
            &operation_id,
            "FAILED",
            cemp_structural::SolverLifecycleState::Failed,
            Some(reason.to_string()),
        );
    };

    // 4. Lifecycle state machine initialization: NotStarted -> Preflight
    let mut sm = cemp_structural::SolverLifecycleStateMachine::new();
    let start_epoch_ms = match current_epoch_ms() {
        Ok(t) => t,
        Err(e) => {
            release_preflight_failure(&e.to_string());
            return Err(e);
        }
    };

    sm.transition_to(
        cemp_structural::SolverLifecycleState::Preflight,
        start_epoch_ms,
        Some("Initiating solver preflight and target model authorization checks".to_string()),
    )
    .map_err(|e| {
        release_preflight_failure(&e.to_string());
        RfemWorkflowError::WorkerRuntime(e.to_string())
    })?;

    let Some(python_exe) = locate_rfem_python_exe() else {
        let fail_ms = current_epoch_ms().unwrap_or(start_epoch_ms);
        sm.transition_to(
            cemp_structural::SolverLifecycleState::Failed,
            fail_ms,
            Some("Python executable not found".to_string()),
        )
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;
        release_preflight_failure("Python executable not found");
        return Err(RfemWorkflowError::PythonExecutableNotFound);
    };

    let Some(worker_script) = locate_rfem_worker_script() else {
        let fail_ms = current_epoch_ms().unwrap_or(start_epoch_ms);
        sm.transition_to(
            cemp_structural::SolverLifecycleState::Failed,
            fail_ms,
            Some("RFEM worker script not found".to_string()),
        )
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;
        release_preflight_failure("Worker script not found");
        return Err(RfemWorkflowError::WorkerScriptNotFound);
    };

    let mut runtime = match acquire_rfem_runtime(workspace, &python_exe, &worker_script, slot).await
    {
        Ok(rt) => rt,
        Err(e) => {
            let fail_ms = current_epoch_ms().unwrap_or(start_epoch_ms);
            let _ = sm.transition_to(
                cemp_structural::SolverLifecycleState::Failed,
                fail_ms,
                Some(format!("Failed to start worker: {e}")),
            );
            release_preflight_failure(&e.to_string());
            return Err(e);
        }
    };

    // 5. Transition: Preflight -> Submitted (dispatched to worker; synchronous RPC limitation documented)
    let submit_epoch_ms = current_epoch_ms().unwrap_or(start_epoch_ms);
    sm.transition_to(
        cemp_structural::SolverLifecycleState::Submitted,
        submit_epoch_ms,
        Some("Analysis request dispatched to RFEM worker".to_string()),
    )
    .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    let payload = serde_json::json!({
        "host": params.host,
        "port": params.port,
        "target_model_name": target_name_opt,
        "expected_model_id": expected_guid_opt,
        "calculate_all": params.calculate_all,
        "loading_ids": params.loading_ids,
        "skip_warnings": params.skip_warnings,
        "allow_active_model_fallback": params.allow_active_model_fallback,
    });

    let op_ctx = OperationContext::default();

    let outcome_result = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: operation_id.clone(),
            capability_id: CAP_RFEM_ANALYSIS_RUN.to_string(),
            operation_context: op_ctx,
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: Some(format!(
                    "analysis_token:{}|client_ref:{}",
                    token.token_signature,
                    params
                        .client_authorization_reference
                        .as_deref()
                        .unwrap_or("none")
                )),
            },
            timeout_ms: 120_000,
            payload,
        })
        .await;

    runtime
        .finish_ephemeral(RFEM_WORKER_ID, "analysis workflow completed")
        .await;

    let finish_epoch_ms = current_epoch_ms().unwrap_or(submit_epoch_ms);
    let sync_note = Some(
        "dlubal.api.rfem.Application.calculate_all()/calculate_specific() is a blocking synchronous gRPC RPC without intermediate progress callbacks; Submitted->Running covers worker execution across that RPC.".to_string(),
    );

    let outcome = match outcome_result {
        Ok(out) => out,
        Err(e) => {
            let msg = e.to_string();
            let is_timeout =
                msg.to_lowercase().contains("timeout") || msg.to_lowercase().contains("timed out");
            let inter_state = if is_timeout {
                cemp_structural::SolverLifecycleState::TimedOut
            } else {
                cemp_structural::SolverLifecycleState::ConnectionLost
            };

            sm.transition_to(
                cemp_structural::SolverLifecycleState::Running,
                submit_epoch_ms,
                Some(
                    "Worker execution entered synchronous RPC wait before interruption".to_string(),
                ),
            )
            .map_err(|te| RfemWorkflowError::WorkerRuntime(te.to_string()))?;

            sm.transition_to(inter_state, finish_epoch_ms, Some(msg.clone()))
                .map_err(|te| RfemWorkflowError::WorkerRuntime(te.to_string()))?;

            // Read-only reconciliation without retrying solver
            let reconcile_report = execute_reconcile_worker_call(
                workspace,
                slot,
                params.host.as_deref(),
                params.port,
                target_name_opt,
                expected_guid_opt.as_deref(),
                None,
                Some(operation_id.clone()),
                Some(correlation_id.clone()),
                false,
            )
            .await;

            let reconcile_epoch_ms = current_epoch_ms().unwrap_or(finish_epoch_ms);
            sm.transition_to(
                cemp_structural::SolverLifecycleState::ReconciliationRequired,
                reconcile_epoch_ms,
                Some(format!(
                    "Read-only reconciliation completed after {:?}: outcome={}",
                    inter_state, reconcile_report.reconciled_outcome
                )),
            )
            .map_err(|te| RfemWorkflowError::WorkerRuntime(te.to_string()))?;

            let _ = AnalysisOperationLedger::finish_operation(
                workspace,
                target_name_for_hash,
                expected_guid_opt.as_deref(),
                &operation_id,
                "RECONCILIATION_REQUIRED",
                cemp_structural::SolverLifecycleState::ReconciliationRequired,
                Some(msg.clone()),
            );

            return Ok(RfemAnalysisRunReport {
                status: "RECONCILIATION_REQUIRED".to_string(),
                lifecycle_state: cemp_structural::SolverLifecycleState::ReconciliationRequired,
                execution_mode: baseline_execution_mode.to_string(),
                operation_id,
                correlation_id,
                analysis_plan_hash,
                model_name: target_name_opt.unwrap_or("").to_string(),
                rfem_model_id: reconcile_report
                    .rfem_model_id
                    .clone()
                    .or(expected_guid_opt),
                succeeded: false,
                has_results_before: reconcile_report.has_results_before,
                has_results: reconcile_report.has_results.unwrap_or(false),
                message: format!(
                    "Worker interruption ({:?}) triggered read-only reconciliation without retry: {}",
                    inter_state, msg
                ),
                warnings: reconcile_report.warnings.clone(),
                diagnostics: vec![cemp_structural::SolverDiagnostic::fatal(
                    if is_timeout {
                        cemp_structural::SolverDiagnosticCode::TimeoutExceeded
                    } else {
                        cemp_structural::SolverDiagnosticCode::InternalSolverError
                    },
                    msg,
                )],
                lifecycle_history: sm.history().to_vec(),
                elapsed_ms: finish_epoch_ms.saturating_sub(start_epoch_ms),
                core_requests_consumed: 0,
                service_requests_consumed: reconcile_report.service_requests_consumed,
                core_requests_attempted: Some(1),
                core_requests_failed: Some(1),
                service_requests_attempted: Some(reconcile_report.service_requests_attempted),
                service_requests_failed: Some(reconcile_report.service_requests_failed),
                dlubal_subscription_requests_before: reconcile_report
                    .dlubal_subscription_requests_before,
                dlubal_subscription_requests_after: reconcile_report
                    .dlubal_subscription_requests_after,
                dlubal_subscription_counter_delta: reconcile_report
                    .dlubal_subscription_counter_delta,
                reconciliation: Some(reconcile_report),
                synchronous_rpc_observation_note: sync_note,
                is_fake_solver: env_mock_mode,
            });
        }
    };

    if outcome.state == OperationState::Succeeded {
        let raw_report: serde_json::Value = outcome.data.unwrap_or_default();
        let execution_mode = raw_report["execution_mode"]
            .as_str()
            .unwrap_or(baseline_execution_mode)
            .to_string();
        let is_fake_solver = raw_report["is_fake_solver"]
            .as_bool()
            .unwrap_or(execution_mode == "mock");

        let model_name = raw_report["model_name"].as_str().unwrap_or("").to_string();
        let rfem_model_id = raw_report["rfem_model_id"]
            .as_str()
            .map(ToString::to_string)
            .or(expected_guid_opt.clone());
        let succeeded = raw_report["succeeded"].as_bool().unwrap_or(false);
        let has_results_before = raw_report["has_results_before"].as_bool();
        let has_results = raw_report["has_results"].as_bool().unwrap_or(false);
        let message = raw_report["message"].as_str().unwrap_or("").to_string();
        let elapsed_ms = raw_report["elapsed_ms"].as_u64().unwrap_or(0);
        let running_epoch_ms = raw_report["running_started_epoch_ms"]
            .as_u64()
            .map(|t| t.clamp(submit_epoch_ms, finish_epoch_ms))
            .unwrap_or(submit_epoch_ms);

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

        let warnings: Vec<String> =
            serde_json::from_value(raw_report["warnings"].clone()).unwrap_or_default();
        let diagnostics: Vec<cemp_structural::SolverDiagnostic> =
            serde_json::from_value(raw_report["diagnostics"].clone()).unwrap_or_default();

        let final_state = if !succeeded {
            cemp_structural::SolverLifecycleState::Failed
        } else if !has_results {
            cemp_structural::SolverLifecycleState::ResultsUnavailable
        } else {
            cemp_structural::SolverLifecycleState::Completed
        };

        let status = match final_state {
            cemp_structural::SolverLifecycleState::Completed => "COMPLETED".to_string(),
            cemp_structural::SolverLifecycleState::ResultsUnavailable => {
                "RESULTS_UNAVAILABLE".to_string()
            }
            _ => "FAILED".to_string(),
        };

        sm.transition_to(
            cemp_structural::SolverLifecycleState::Running,
            running_epoch_ms,
            Some("Worker invoked Dlubal calculation RPC".to_string()),
        )
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

        sm.transition_to(final_state, finish_epoch_ms, Some(message.clone()))
            .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

        let _ = AnalysisOperationLedger::finish_operation(
            workspace,
            target_name_for_hash,
            expected_guid_opt.as_deref(),
            &operation_id,
            &status,
            final_state,
            Some(message.clone()),
        );

        Ok(RfemAnalysisRunReport {
            status,
            lifecycle_state: final_state,
            execution_mode,
            operation_id,
            correlation_id,
            analysis_plan_hash,
            model_name,
            rfem_model_id,
            succeeded,
            has_results_before,
            has_results,
            message,
            warnings,
            diagnostics,
            lifecycle_history: sm.history().to_vec(),
            elapsed_ms,
            core_requests_consumed,
            service_requests_consumed,
            core_requests_attempted,
            core_requests_failed,
            service_requests_attempted,
            service_requests_failed,
            dlubal_subscription_requests_before,
            dlubal_subscription_requests_after,
            dlubal_subscription_counter_delta,
            reconciliation: None,
            synchronous_rpc_observation_note: sync_note,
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
        let details = err_obj.details.unwrap_or(serde_json::Value::Null);

        let execution_mode = details["execution_mode"]
            .as_str()
            .unwrap_or(baseline_execution_mode)
            .to_string();
        // CRITICAL: Never fabricate is_fake_solver=true when execution_mode is "live"!
        let is_fake_solver = details["is_fake_solver"]
            .as_bool()
            .unwrap_or(execution_mode == "mock");

        let phase = details["phase"].as_str().unwrap_or("");
        let is_timeout = code.contains("TIMEOUT")
            || details["failure_kind"].as_str() == Some("timeout")
            || message.to_lowercase().contains("timed out");
        let is_connection_lost = code.contains("CONNECTION_LOST")
            || details["failure_kind"].as_str() == Some("connection_lost");
        let needs_reconcile = is_timeout
            || is_connection_lost
            || details["reconciliation_required"]
                .as_bool()
                .unwrap_or(false);

        let model_name = details["model_name"]
            .as_str()
            .map(ToString::to_string)
            .or_else(|| target_name_opt.map(ToString::to_string))
            .unwrap_or_default();
        let rfem_model_id = details["rfem_model_id"]
            .as_str()
            .map(ToString::to_string)
            .or(expected_guid_opt.clone());
        let has_results_before = details["has_results_before"].as_bool();
        let elapsed_ms = details["elapsed_ms"]
            .as_u64()
            .unwrap_or_else(|| finish_epoch_ms.saturating_sub(start_epoch_ms));
        let core_requests_consumed = details["core_requests_consumed"].as_u64().unwrap_or(0) as u32;
        let service_requests_consumed =
            details["service_requests_consumed"].as_u64().unwrap_or(0) as u32;
        let core_requests_attempted = details["core_requests_attempted"]
            .as_u64()
            .map(|v| v as u32);
        let core_requests_failed = details["core_requests_failed"].as_u64().map(|v| v as u32);
        let service_requests_attempted = details["service_requests_attempted"]
            .as_u64()
            .map(|v| v as u32);
        let service_requests_failed = details["service_requests_failed"]
            .as_u64()
            .map(|v| v as u32);
        let dlubal_subscription_requests_before =
            details["dlubal_subscription_requests_before"].as_i64();
        let dlubal_subscription_requests_after =
            details["dlubal_subscription_requests_after"].as_i64();
        let dlubal_subscription_counter_delta =
            details["dlubal_subscription_counter_delta"].as_i64();
        let warnings: Vec<String> =
            serde_json::from_value(details["warnings"].clone()).unwrap_or_default();

        let mut diagnostics: Vec<cemp_structural::SolverDiagnostic> =
            if let Ok(diag_list) = serde_json::from_value(details.clone()) {
                diag_list
            } else if let Some(diag_val) = details.get("diagnostics") {
                serde_json::from_value(diag_val.clone()).unwrap_or_default()
            } else {
                Vec::new()
            };

        if diagnostics.is_empty() {
            let diag_code = match code.as_str() {
                "ERR_MODEL_NOT_FOUND"
                | "ERR_MODEL_ID_MISMATCH"
                | "ERR_AMBIGUOUS_TARGET_MODEL"
                | "ERR_NO_ACTIVE_MODEL"
                | "ERR_TARGET_MODEL_REQUIRED" => {
                    cemp_structural::SolverDiagnosticCode::ModelNotFound
                }
                "ERR_SOLVER_TIMEOUT" | "ERR_CALCULATION_TIMED_OUT" => {
                    cemp_structural::SolverDiagnosticCode::TimeoutExceeded
                }
                _ => cemp_structural::SolverDiagnosticCode::InternalSolverError,
            };
            diagnostics.push(cemp_structural::SolverDiagnostic::fatal(
                diag_code,
                format!("{code}: {message}"),
            ));
        }

        if phase == "preflight" {
            sm.transition_to(
                cemp_structural::SolverLifecycleState::Failed,
                finish_epoch_ms,
                Some(format!(
                    "Worker preflight rejected request ({code}): {message}"
                )),
            )
            .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

            let _ = AnalysisOperationLedger::finish_operation(
                workspace,
                target_name_for_hash,
                expected_guid_opt.as_deref(),
                &operation_id,
                "FAILED",
                cemp_structural::SolverLifecycleState::Failed,
                Some(message.clone()),
            );

            return Ok(RfemAnalysisRunReport {
                status: "FAILED".to_string(),
                lifecycle_state: cemp_structural::SolverLifecycleState::Failed,
                execution_mode,
                operation_id,
                correlation_id,
                analysis_plan_hash,
                model_name,
                rfem_model_id,
                succeeded: false,
                has_results_before,
                has_results: false,
                message,
                warnings,
                diagnostics,
                lifecycle_history: sm.history().to_vec(),
                elapsed_ms,
                core_requests_consumed,
                service_requests_consumed,
                core_requests_attempted,
                core_requests_failed,
                service_requests_attempted,
                service_requests_failed,
                dlubal_subscription_requests_before,
                dlubal_subscription_requests_after,
                dlubal_subscription_counter_delta,
                reconciliation: None,
                synchronous_rpc_observation_note: sync_note,
                is_fake_solver,
            });
        }

        let running_epoch_ms = details["running_started_epoch_ms"]
            .as_u64()
            .map(|t| t.clamp(submit_epoch_ms, finish_epoch_ms))
            .unwrap_or(submit_epoch_ms);
        sm.transition_to(
            cemp_structural::SolverLifecycleState::Running,
            running_epoch_ms,
            Some("Worker initiated solver RPC".to_string()),
        )
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

        let intermediate_state = if is_timeout {
            cemp_structural::SolverLifecycleState::TimedOut
        } else if is_connection_lost {
            cemp_structural::SolverLifecycleState::ConnectionLost
        } else {
            cemp_structural::SolverLifecycleState::Failed
        };

        sm.transition_to(intermediate_state, finish_epoch_ms, Some(message.clone()))
            .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

        if needs_reconcile {
            let reconcile_report = execute_reconcile_worker_call(
                workspace,
                slot,
                params.host.as_deref(),
                params.port,
                target_name_opt,
                expected_guid_opt.as_deref(),
                has_results_before,
                Some(operation_id.clone()),
                Some(correlation_id.clone()),
                false,
            )
            .await;

            let reconcile_ms = current_epoch_ms().unwrap_or(finish_epoch_ms);
            sm.transition_to(
                cemp_structural::SolverLifecycleState::ReconciliationRequired,
                reconcile_ms,
                Some(format!(
                    "Read-only reconciliation checked RFEM state: {}",
                    reconcile_report.reconciled_outcome
                )),
            )
            .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

            let _ = AnalysisOperationLedger::finish_operation(
                workspace,
                target_name_for_hash,
                expected_guid_opt.as_deref(),
                &operation_id,
                "RECONCILIATION_REQUIRED",
                cemp_structural::SolverLifecycleState::ReconciliationRequired,
                Some(message.clone()),
            );

            let total_svc_consumed =
                service_requests_consumed + reconcile_report.service_requests_consumed;
            let total_svc_attempted = service_requests_attempted.unwrap_or(0)
                + reconcile_report.service_requests_attempted;
            let total_svc_failed =
                service_requests_failed.unwrap_or(0) + reconcile_report.service_requests_failed;

            return Ok(RfemAnalysisRunReport {
                status: "RECONCILIATION_REQUIRED".to_string(),
                lifecycle_state: cemp_structural::SolverLifecycleState::ReconciliationRequired,
                execution_mode,
                operation_id,
                correlation_id,
                analysis_plan_hash,
                model_name,
                rfem_model_id: reconcile_report.rfem_model_id.clone().or(rfem_model_id),
                succeeded: details["calculation_succeeded"].as_bool().unwrap_or(false),
                has_results_before,
                has_results: reconcile_report.has_results.unwrap_or(false),
                message,
                warnings,
                diagnostics,
                lifecycle_history: sm.history().to_vec(),
                elapsed_ms,
                core_requests_consumed,
                service_requests_consumed: total_svc_consumed,
                core_requests_attempted,
                core_requests_failed,
                service_requests_attempted: Some(total_svc_attempted),
                service_requests_failed: Some(total_svc_failed),
                dlubal_subscription_requests_before: dlubal_subscription_requests_before
                    .or(reconcile_report.dlubal_subscription_requests_before),
                dlubal_subscription_requests_after: reconcile_report
                    .dlubal_subscription_requests_after
                    .or(dlubal_subscription_requests_after),
                dlubal_subscription_counter_delta: dlubal_subscription_counter_delta
                    .or(reconcile_report.dlubal_subscription_counter_delta),
                reconciliation: Some(reconcile_report),
                synchronous_rpc_observation_note: sync_note,
                is_fake_solver,
            });
        }

        let _ = AnalysisOperationLedger::finish_operation(
            workspace,
            target_name_for_hash,
            expected_guid_opt.as_deref(),
            &operation_id,
            "FAILED",
            cemp_structural::SolverLifecycleState::Failed,
            Some(message.clone()),
        );

        Ok(RfemAnalysisRunReport {
            status: "FAILED".to_string(),
            lifecycle_state: cemp_structural::SolverLifecycleState::Failed,
            execution_mode,
            operation_id,
            correlation_id,
            analysis_plan_hash,
            model_name,
            rfem_model_id,
            succeeded: false,
            has_results_before,
            has_results: false,
            message,
            warnings,
            diagnostics,
            lifecycle_history: sm.history().to_vec(),
            elapsed_ms,
            core_requests_consumed,
            service_requests_consumed,
            core_requests_attempted,
            core_requests_failed,
            service_requests_attempted,
            service_requests_failed,
            dlubal_subscription_requests_before,
            dlubal_subscription_requests_after,
            dlubal_subscription_counter_delta,
            reconciliation: None,
            synchronous_rpc_observation_note: sync_note,
            is_fake_solver,
        })
    }
}

// -----------------------------------------------------------------------------
// M6.5 Results Extraction, EngineeringTables, Persistence & Readback Verification
// -----------------------------------------------------------------------------

/// Persisted result bundle verification summary from disk readback.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PersistedResultBundleVerification {
    pub relative_path: String,
    pub persisted_bytes: u64,
    pub file_sha256: String,
    pub readback_sha256: String,
    pub canonical_bundle_sha256: String,
    pub readback_verified: bool,
    pub manifest_registered: bool,
}

fn validate_results_display_units(
    length_unit: cemp_units::EngineeringUnit,
    angle_unit: cemp_units::EngineeringUnit,
    force_unit: cemp_units::EngineeringUnit,
    moment_unit: cemp_units::EngineeringUnit,
) -> Result<(), RfemWorkflowError> {
    let checks = [
        (
            "display_length_unit",
            cemp_units::Dimension::Length,
            length_unit,
        ),
        (
            "display_angle_unit",
            cemp_units::Dimension::Angle,
            angle_unit,
        ),
        (
            "display_force_unit",
            cemp_units::Dimension::Force,
            force_unit,
        ),
        (
            "display_moment_unit",
            cemp_units::Dimension::Moment,
            moment_unit,
        ),
    ];
    for (name, expected_dim, actual) in checks {
        if actual.dimension() != expected_dim {
            return Err(RfemWorkflowError::ModelValidation(format!(
                "Invalid {name} '{}': expected dimension {:?}, got {:?}",
                actual.symbol(),
                expected_dim,
                actual.dimension()
            )));
        }
    }
    Ok(())
}

/// Persists a validated `StructuralResultBundle` atomically inside `workspace` and performs
/// independent byte-for-byte SHA-256 and deserialization readback verification (`WorkflowVerified`).
pub fn persist_and_verify_result_bundle(
    workspace: &Path,
    rel_output_path: &str,
    bundle: &cemp_structural::StructuralResultBundle,
) -> Result<PersistedResultBundleVerification, RfemWorkflowError> {
    bundle
        .validate()
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    let expected_canonical_sha = bundle
        .canonical_sha256()
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;

    let norm_rel = cemp_project::manifest::normalize_rel_path_str(rel_output_path)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    let safe_path = cemp_project::manifest::resolve_safe_workspace_path(workspace, &norm_rel)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;

    if safe_path.is_dir() {
        return Err(RfemWorkflowError::ModelValidation(format!(
            "Target output path '{}' points to a directory.",
            norm_rel
        )));
    }

    if let Some(parent) = safe_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            RfemWorkflowError::WorkerRuntime(format!(
                "Failed to create parent directory for '{}': {e}",
                norm_rel
            ))
        })?;
    }

    // Re-check canonical containment after creating any missing parent directories.
    let verified_target = cemp_project::manifest::resolve_safe_workspace_path(workspace, &norm_rel)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    if verified_target.parent().is_none() {
        return Err(RfemWorkflowError::ModelValidation(
            "Resolved output path has no parent directory.".into(),
        ));
    }

    let json_bytes = serde_json::to_vec_pretty(bundle)
        .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;
    let file_sha256 = hex::encode(sha2::Sha256::digest(&json_bytes));

    cemp_project::write_file_atomically(&verified_target, &json_bytes).map_err(|e| {
        RfemWorkflowError::WorkerRuntime(format!(
            "Failed to persist result bundle to '{}': {e}",
            verified_target.display()
        ))
    })?;

    verify_persisted_result_bundle_on_disk(
        workspace,
        &norm_rel,
        &file_sha256,
        &expected_canonical_sha,
    )
}

/// Reads a persisted `StructuralResultBundle` back from disk and verifies SHA-256 and domain integrity.
pub fn verify_persisted_result_bundle_on_disk(
    workspace: &Path,
    rel_output_path: &str,
    expected_file_sha256: &str,
    expected_canonical_bundle_sha256: &str,
) -> Result<PersistedResultBundleVerification, RfemWorkflowError> {
    let norm_rel = cemp_project::manifest::normalize_rel_path_str(rel_output_path)
        .map_err(|e| RfemWorkflowError::VerificationFailed(e.to_string()))?;
    let safe_path = cemp_project::manifest::resolve_safe_workspace_path(workspace, &norm_rel)
        .map_err(|e| RfemWorkflowError::VerificationFailed(e.to_string()))?;

    let readback_bytes = std::fs::read(&safe_path).map_err(|e| {
        RfemWorkflowError::VerificationFailed(format!(
            "Failed to read persisted result bundle back from '{}': {e}",
            safe_path.display()
        ))
    })?;

    let readback_sha256 = hex::encode(sha2::Sha256::digest(&readback_bytes));
    if readback_sha256 != expected_file_sha256 {
        return Err(RfemWorkflowError::VerificationFailed(format!(
            "Disk readback SHA-256 mismatch for '{}': expected {}, observed {}",
            norm_rel, expected_file_sha256, readback_sha256
        )));
    }

    let parsed_bundle: cemp_structural::StructuralResultBundle =
        serde_json::from_slice(&readback_bytes).map_err(|e| {
            RfemWorkflowError::VerificationFailed(format!(
                "Persisted result bundle '{}' failed JSON readback deserialization: {e}",
                norm_rel
            ))
        })?;

    parsed_bundle.validate().map_err(|e| {
        RfemWorkflowError::VerificationFailed(format!(
            "Persisted result bundle '{}' failed domain/EngineeringTable readback validation: {e}",
            norm_rel
        ))
    })?;

    let actual_canonical = parsed_bundle.canonical_sha256().map_err(|e| {
        RfemWorkflowError::VerificationFailed(format!(
            "Persisted result bundle '{}' failed canonical hash check: {e}",
            norm_rel
        ))
    })?;
    if actual_canonical != expected_canonical_bundle_sha256 {
        return Err(RfemWorkflowError::VerificationFailed(format!(
            "Persisted result bundle '{}' canonical hash mismatch after readback: expected {}, got {}",
            norm_rel, expected_canonical_bundle_sha256, actual_canonical
        )));
    }

    let manifest_registered = cemp_project::ArtifactManifest::register_artifact_with_lock(
        workspace,
        &norm_rel,
        cemp_project::ArtifactType::MetadataJson,
    )
    .map_err(|e| {
        RfemWorkflowError::VerificationFailed(format!(
            "Failed to register verified result bundle in manifest.json: {e}"
        ))
    })?;

    Ok(PersistedResultBundleVerification {
        relative_path: norm_rel,
        persisted_bytes: readback_bytes.len() as u64,
        file_sha256: expected_file_sha256.to_string(),
        readback_sha256,
        canonical_bundle_sha256: actual_canonical,
        readback_verified: true,
        manifest_registered,
    })
}

/// Orchestrates `cemp_rfem_results_preview` (non-mutating, deterministic plan & `results-` HMAC token, 0 Core quota).
pub fn preview_rfem_results_workflow(
    workspace: &Path,
    params: &RfemResultsPreviewParams,
) -> Result<RfemResultsPreviewReport, RfemWorkflowError> {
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
            "target_model_name cannot be empty or whitespace for results preview".to_string(),
        ));
    }

    let length_unit = params
        .display_length_unit
        .unwrap_or(cemp_units::EngineeringUnit::M);
    let angle_unit = params
        .display_angle_unit
        .unwrap_or(cemp_units::EngineeringUnit::Rad);
    let force_unit = params
        .display_force_unit
        .unwrap_or(cemp_units::EngineeringUnit::N);
    let moment_unit = params
        .display_moment_unit
        .unwrap_or(cemp_units::EngineeringUnit::Nm);
    validate_results_display_units(length_unit, angle_unit, force_unit, moment_unit)?;

    let raw_output = params
        .output_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| default_results_output_path(target_name));
    let output_path = cemp_project::manifest::normalize_rel_path_str(&raw_output)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    let _ = cemp_project::manifest::resolve_safe_workspace_path(workspace, &output_path)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;

    let project_id = params.project_id.as_deref().unwrap_or("DEFAULT").trim();
    let revision = params.revision.as_deref().unwrap_or("1").trim();
    let host = params.host.as_deref().unwrap_or("127.0.0.1");
    let port = params.port.unwrap_or(9000);
    let endpoint = format!("{host}:{port}");
    let expected_model_id = params
        .expected_model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());
    let loading_filter = canonicalize_loading_filter(params.loading_filter.as_deref());

    let results_plan_hash = compute_canonical_results_plan_hash(
        target_name,
        expected_model_id.as_deref(),
        &loading_filter,
        &output_path,
        length_unit,
        angle_unit,
        force_unit,
        moment_unit,
        project_id,
        revision,
        &endpoint,
    )
    .map_err(RfemWorkflowError::Serialization)?;

    let mut planned_result_types = vec![
        "STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS".to_string(),
        "STATIC_ANALYSIS_NODES_SUPPORT_FORCES".to_string(),
        "STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES".to_string(),
    ];
    let mut estimated_core_requests = 3u32;
    if params.include_surface_results {
        planned_result_types
            .push("STATIC_ANALYSIS_SURFACES_BASIC_INTERNAL_FORCES_GRID_POINTS".to_string());
        estimated_core_requests += 1;
    }
    if params.include_dynamic {
        planned_result_types.extend([
            "MODAL_ANALYSIS_EFFECTIVE_MODAL_MASSES".to_string(),
            "MODAL_ANALYSIS_NODES_MODE_SHAPE".to_string(),
            "TIME_HISTORY_ANALYSIS_NODES_GLOBAL_DEFORMATIONS".to_string(),
        ]);
        estimated_core_requests += 3;
    }
    let estimated_service_requests = 4u32;

    let approval_token = RfemResultsApprovalToken::generate(
        &results_plan_hash,
        target_name,
        expected_model_id.as_deref(),
        &loading_filter,
        &output_path,
        project_id,
        revision,
        &endpoint,
        estimated_core_requests,
        900,
    )
    .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    Ok(RfemResultsPreviewReport {
        status: "RESULTS_PREVIEW_READY".to_string(),
        target_model_name: target_name.to_string(),
        expected_model_id,
        loading_filter,
        output_path,
        display_length_unit: length_unit,
        display_angle_unit: angle_unit,
        display_force_unit: force_unit,
        display_moment_unit: moment_unit,
        project_id: project_id.to_string(),
        revision: revision.to_string(),
        estimated_core_requests,
        estimated_service_requests,
        planned_result_types,
        validation_passed: true,
        diagnostics: Vec::new(),
        results_plan_hash,
        approval_token,
    })
}

/// Builds the canonical operator confirmation phrase for live results extraction.
/// Phrase format: `EXTRACT <TARGET_MODEL_NAME> <GUID_PREFIX> <HASH_PREFIX>` (8-char prefixes).
pub fn build_results_confirmation_phrase(
    target_model_name: &str,
    expected_model_id: Option<&str>,
    results_plan_hash: &str,
) -> String {
    let guid_prefix = expected_model_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|g| &g[..g.len().min(8)])
        .unwrap_or("ANYGUID");
    let hash_prefix = &results_plan_hash[..results_plan_hash.len().min(8)];
    format!(
        "EXTRACT {} {} {}",
        target_model_name.trim(),
        guid_prefix,
        hash_prefix
    )
}

/// Verifies whether operator input matches the canonical live results extraction phrase.
pub fn verify_results_confirmation_phrase(
    target_model_name: &str,
    expected_model_id: Option<&str>,
    results_plan_hash: &str,
    input: &str,
) -> bool {
    let expected =
        build_results_confirmation_phrase(target_model_name, expected_model_id, results_plan_hash);
    input.trim() == expected
}

/// Builds operator-facing JSON details from a results preview report and optional worker observation.
pub fn build_harness_results_preview_details(
    preview: &RfemResultsPreviewReport,
    worker_observation: Option<&serde_json::Value>,
) -> serde_json::Value {
    let guid_arg = preview
        .expected_model_id
        .as_deref()
        .map(|g| format!(" --expected-model-id {g}"))
        .unwrap_or_default();
    let out_arg = format!(" --results-output {}", preview.output_path);
    serde_json::json!({
        "status": preview.status,
        "target_model_name": preview.target_model_name,
        "expected_model_id": preview.expected_model_id,
        "loading_filter": preview.loading_filter,
        "output_path": preview.output_path,
        "display_units": {
            "length": preview.display_length_unit.symbol(),
            "angle": preview.display_angle_unit.symbol(),
            "force": preview.display_force_unit.symbol(),
            "moment": preview.display_moment_unit.symbol(),
        },
        "project_id": preview.project_id,
        "revision": preview.revision,
        "results_plan_hash": preview.results_plan_hash,
        "planned_result_types": preview.planned_result_types,
        "estimated_core_requests": preview.estimated_core_requests,
        "estimated_service_requests": preview.estimated_service_requests,
        "observation": worker_observation,
        "confirmation_phrase": build_results_confirmation_phrase(
            &preview.target_model_name,
            preview.expected_model_id.as_deref(),
            &preview.results_plan_hash,
        ),
        "extract_command": format!(
            "cargo run -p cemp-mcp --bin cemp-rfem-harness -- --extract-results-live --target-model-name {}{}{} --expected-plan-hash {}",
            preview.target_model_name, guid_arg, out_arg, preview.results_plan_hash
        ),
    })
}

/// Executes read-only worker `rfem.results.preview` (0 Core quota cost) to inspect `has_results()` and loadings.
pub async fn observe_rfem_results_preview_workflow(
    workspace: &Path,
    host: Option<&str>,
    port: Option<u16>,
    target_model_name: &str,
    expected_model_id: Option<&str>,
    loading_filter: Option<&[String]>,
) -> Result<serde_json::Value, RfemWorkflowError> {
    observe_rfem_results_preview_workflow_inner(
        workspace,
        None,
        host,
        port,
        target_model_name,
        expected_model_id,
        loading_filter,
    )
    .await
}

/// Executes read-only worker `rfem.results.preview` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn observe_rfem_results_preview_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    host: Option<&str>,
    port: Option<u16>,
    target_model_name: &str,
    expected_model_id: Option<&str>,
    loading_filter: Option<&[String]>,
) -> Result<serde_json::Value, RfemWorkflowError> {
    observe_rfem_results_preview_workflow_inner(
        workspace,
        Some(slot),
        host,
        port,
        target_model_name,
        expected_model_id,
        loading_filter,
    )
    .await
}

async fn observe_rfem_results_preview_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    host: Option<&str>,
    port: Option<u16>,
    target_model_name: &str,
    expected_model_id: Option<&str>,
    loading_filter: Option<&[String]>,
) -> Result<serde_json::Value, RfemWorkflowError> {
    validate_rfem_endpoint(host, port).map_err(RfemWorkflowError::EndpointSecurity)?;
    if !cfg!(windows) {
        return Err(RfemWorkflowError::UnsupportedPlatform(
            "RFEM 6 worker requires Windows/x86_64 host platform.".to_string(),
        ));
    }

    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;

    let mut runtime = acquire_rfem_runtime(workspace, &python_exe, &worker_script, slot).await?;

    let payload = serde_json::json!({
        "host": host.unwrap_or("127.0.0.1"),
        "port": port.unwrap_or(9000),
        "target_model_name": target_model_name.trim(),
        "expected_model_id": expected_model_id,
        "loading_filter": loading_filter,
    });

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: format!("op-rfem-results-prev-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_RFEM_RESULTS_PREVIEW.to_string(),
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

    runtime
        .finish_ephemeral(RFEM_WORKER_ID, "results preview completed")
        .await;

    if outcome.state == OperationState::Succeeded {
        Ok(outcome.data.unwrap_or_default())
    } else {
        let err = outcome.error.unwrap_or_else(|| {
            cemp_adapter_api::StructuredWorkerError::new(
                "ERR_OPERATION_FAILED",
                "rfem.results.preview failed without details",
            )
        });
        Err(RfemWorkflowError::OperationFailed {
            code: err.code,
            message: err.message,
        })
    }
}

/// Orchestrates `cemp_rfem_results_extract`:
/// verifies approval + `results-` HMAC token + nonce consumption -> calls Python `rfem.results.extract` ->
/// normalizes into `StructuralResultBundle` with `EngineeringTable`s -> atomic persist + SHA-256 disk readback verification (`WorkflowVerified`).
pub async fn extract_rfem_results_workflow(
    workspace: &Path,
    params: &RfemResultsExtractParams,
) -> Result<RfemResultsExtractReport, RfemWorkflowError> {
    extract_rfem_results_workflow_inner(workspace, None, params).await
}

/// Executes `cemp_rfem_results_extract` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn extract_rfem_results_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &RfemResultsExtractParams,
) -> Result<RfemResultsExtractReport, RfemWorkflowError> {
    extract_rfem_results_workflow_inner(workspace, Some(slot), params).await
}

async fn extract_rfem_results_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    params: &RfemResultsExtractParams,
) -> Result<RfemResultsExtractReport, RfemWorkflowError> {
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

    let length_unit = params
        .display_length_unit
        .unwrap_or(cemp_units::EngineeringUnit::M);
    let angle_unit = params
        .display_angle_unit
        .unwrap_or(cemp_units::EngineeringUnit::Rad);
    let force_unit = params
        .display_force_unit
        .unwrap_or(cemp_units::EngineeringUnit::N);
    let moment_unit = params
        .display_moment_unit
        .unwrap_or(cemp_units::EngineeringUnit::Nm);
    validate_results_display_units(length_unit, angle_unit, force_unit, moment_unit)?;

    let raw_output = params
        .output_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| default_results_output_path(target_name));
    let output_path = cemp_project::manifest::normalize_rel_path_str(&raw_output)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    let _ = cemp_project::manifest::resolve_safe_workspace_path(workspace, &output_path)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;

    let project_id = params.project_id.as_deref().unwrap_or("DEFAULT").trim();
    let revision = params.revision.as_deref().unwrap_or("1").trim();
    let host = params.host.as_deref().unwrap_or("127.0.0.1");
    let port = params.port.unwrap_or(9000);
    let endpoint = format!("{host}:{port}");
    let expected_guid_opt = params
        .expected_model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());
    let loading_filter = canonicalize_loading_filter(params.loading_filter.as_deref());

    let results_plan_hash = compute_canonical_results_plan_hash(
        target_name,
        expected_guid_opt.as_deref(),
        &loading_filter,
        &output_path,
        length_unit,
        angle_unit,
        force_unit,
        moment_unit,
        project_id,
        revision,
        &endpoint,
    )
    .map_err(RfemWorkflowError::Serialization)?;

    params
        .approval_token
        .verify(
            &results_plan_hash,
            target_name,
            expected_guid_opt.as_deref(),
            &loading_filter,
            &output_path,
            project_id,
            revision,
            &endpoint,
        )
        .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    ApprovalLedger::consume_nonce(Some(workspace), &params.approval_token.nonce)
        .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;

    let mut runtime = acquire_rfem_runtime(workspace, &python_exe, &worker_script, slot).await?;

    let operation_id = format!("op-rfem-results-{}", uuid::Uuid::new_v4());
    let correlation_id = format!("corr-rfem-results-{}", uuid::Uuid::new_v4());
    let start_ms = current_epoch_ms()?;

    let payload = serde_json::json!({
        "host": host,
        "port": port,
        "target_model_name": target_name,
        "expected_model_id": expected_guid_opt,
        "loading_filter": if loading_filter.is_empty() { serde_json::Value::Null } else { serde_json::json!(loading_filter) },
        "include_surface_results": params.include_surface_results,
    });

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: operation_id.clone(),
            capability_id: CAP_RFEM_RESULTS_EXTRACT.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::DeliverableExport,
                approved: true,
                approval_reference: Some(params.approval_token.nonce.clone()),
            },
            timeout_ms: 120_000,
            payload,
        })
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    runtime
        .finish_ephemeral(RFEM_WORKER_ID, "results extraction completed")
        .await;

    let elapsed_ms = current_epoch_ms()?.saturating_sub(start_ms);

    if outcome.state != OperationState::Succeeded {
        let err = outcome.error.unwrap_or_else(|| {
            cemp_adapter_api::StructuredWorkerError::new(
                "ERR_RESULTS_EXTRACTION_FAILED",
                "rfem.results.extract failed without error details",
            )
        });
        return Err(RfemWorkflowError::OperationFailed {
            code: err.code,
            message: err.message,
        });
    }

    let raw = outcome.data.unwrap_or_default();
    let env_mock_mode = std::env::var("CEMP_TEST_MOCK_SOLVER").ok().as_deref() == Some("1");
    let execution_mode = raw["execution_mode"]
        .as_str()
        .unwrap_or(if env_mock_mode { "mock" } else { "live" })
        .to_string();
    let is_fake_solver = raw["is_fake_solver"]
        .as_bool()
        .unwrap_or(env_mock_mode || execution_mode == "mock");

    let result_set: cemp_structural::StructuralResultSet =
        serde_json::from_value(raw["result_set"].clone()).map_err(|e| {
            RfemWorkflowError::Serialization(format!(
                "Worker result_set failed strict typed deserialization: {e}"
            ))
        })?;

    result_set
        .validate()
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;

    let rev_u64 = revision.parse::<u64>().ok();
    let tables = result_set
        .to_engineering_tables(
            Some(project_id),
            rev_u64,
            length_unit,
            angle_unit,
            force_unit,
            moment_unit,
        )
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    let summary = result_set.summary();
    let bundle = cemp_structural::StructuralResultBundle {
        schema_version: cemp_structural::STRUCTURAL_RESULT_BUNDLE_SCHEMA_VERSION.to_string(),
        project_id: Some(project_id.to_string()),
        project_revision: rev_u64,
        result_set,
        summary,
        tables,
    };

    let persisted = persist_and_verify_result_bundle(workspace, &output_path, &bundle)?;

    Ok(RfemResultsExtractReport {
        status: "RESULTS_EXTRACTED_VERIFIED".to_string(),
        verification_level: "WorkflowVerified".to_string(),
        execution_mode,
        operation_id,
        correlation_id,
        results_plan_hash,
        model_name: raw["model_name"]
            .as_str()
            .unwrap_or(target_name)
            .to_string(),
        rfem_model_id: raw["rfem_model_id"]
            .as_str()
            .map(ToString::to_string)
            .or(expected_guid_opt),
        has_results: raw["has_results"].as_bool().unwrap_or(true),
        output_path: persisted.relative_path,
        persisted_bytes: persisted.persisted_bytes,
        file_sha256: persisted.file_sha256,
        readback_sha256: persisted.readback_sha256,
        readback_verified: persisted.readback_verified,
        manifest_registered: persisted.manifest_registered,
        bundle,
        core_requests_consumed: raw["core_requests_consumed"].as_u64().unwrap_or(0) as u32,
        service_requests_consumed: raw["service_requests_consumed"].as_u64().unwrap_or(0) as u32,
        core_requests_attempted: raw["core_requests_attempted"].as_u64().map(|v| v as u32),
        core_requests_failed: raw["core_requests_failed"].as_u64().map(|v| v as u32),
        service_requests_attempted: raw["service_requests_attempted"].as_u64().map(|v| v as u32),
        service_requests_failed: raw["service_requests_failed"].as_u64().map(|v| v as u32),
        dlubal_subscription_requests_before: raw["dlubal_subscription_requests_before"].as_i64(),
        dlubal_subscription_requests_after: raw["dlubal_subscription_requests_after"].as_i64(),
        dlubal_subscription_counter_delta: raw["dlubal_subscription_counter_delta"].as_i64(),
        elapsed_ms,
        is_fake_solver,
    })
}

/// Orchestrates `cemp_rfem_dynamic_results_extract` on an ephemeral `WorkerRuntime`.
pub async fn extract_rfem_dynamic_results_workflow(
    workspace: &Path,
    params: &RfemDynamicResultsExtractParams,
) -> Result<RfemDynamicResultsExtractReport, RfemWorkflowError> {
    extract_rfem_dynamic_results_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_rfem_dynamic_results_extract` on a persistent server-scoped `WorkerRuntime`.
pub async fn extract_rfem_dynamic_results_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &RfemDynamicResultsExtractParams,
) -> Result<RfemDynamicResultsExtractReport, RfemWorkflowError> {
    extract_rfem_dynamic_results_workflow_inner(workspace, Some(slot), params).await
}

async fn extract_rfem_dynamic_results_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    params: &RfemDynamicResultsExtractParams,
) -> Result<RfemDynamicResultsExtractReport, RfemWorkflowError> {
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

    let raw_output = params
        .output_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| default_results_output_path(target_name));
    let output_path = cemp_project::manifest::normalize_rel_path_str(&raw_output)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    let safe_out_path =
        cemp_project::manifest::resolve_safe_workspace_path(workspace, &output_path)
            .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    if safe_out_path.is_dir() {
        return Err(RfemWorkflowError::ModelValidation(format!(
            "Target output path '{}' points to a directory.",
            output_path
        )));
    }

    let project_id = params.project_id.as_deref().unwrap_or("DEFAULT").trim();
    let revision = params.revision.as_deref().unwrap_or("1").trim();
    let host = params.host.as_deref().unwrap_or("127.0.0.1");
    let port = params.port.unwrap_or(9000);
    let endpoint = format!("{host}:{port}");
    let expected_guid_opt = params
        .expected_model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());
    let loading_filter: Vec<String> = params.approval_token.loading_filter.clone();

    let results_plan_hash = compute_canonical_results_plan_hash(
        target_name,
        expected_guid_opt.as_deref(),
        &loading_filter,
        &output_path,
        cemp_units::EngineeringUnit::M,
        cemp_units::EngineeringUnit::Rad,
        cemp_units::EngineeringUnit::N,
        cemp_units::EngineeringUnit::Nm,
        project_id,
        revision,
        &endpoint,
    )
    .map_err(RfemWorkflowError::Serialization)?;

    params
        .approval_token
        .verify(
            &results_plan_hash,
            target_name,
            expected_guid_opt.as_deref(),
            &loading_filter,
            &output_path,
            project_id,
            revision,
            &endpoint,
        )
        .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    ApprovalLedger::consume_nonce(Some(workspace), &params.approval_token.nonce)
        .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;
    let mut runtime = acquire_rfem_runtime(workspace, &python_exe, &worker_script, slot).await?;

    let operation_id = format!("op-rfem-dyn-{}", uuid::Uuid::new_v4());
    let correlation_id = format!("corr-rfem-dyn-{}", uuid::Uuid::new_v4());
    let start_ms = current_epoch_ms()?;

    let payload = serde_json::json!({
        "host": host,
        "port": port,
        "target_model_name": target_name,
        "expected_model_id": expected_guid_opt,
        "modal_setting_id": params.modal_setting_id.unwrap_or(1),
        "time_history_case_ids": params.time_history_case_ids.clone().unwrap_or_else(|| vec![1]),
    });

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: operation_id.clone(),
            capability_id: CAP_RFEM_DYNAMIC_RESULTS_EXTRACT.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::DeliverableExport,
                approved: true,
                approval_reference: Some(params.approval_token.nonce.clone()),
            },
            timeout_ms: 120_000,
            payload,
        })
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    runtime
        .finish_ephemeral(RFEM_WORKER_ID, "dynamic results extraction completed")
        .await;
    let elapsed_ms = current_epoch_ms()?.saturating_sub(start_ms);

    if outcome.state != OperationState::Succeeded {
        let err = outcome.error.unwrap_or_else(|| {
            cemp_adapter_api::StructuredWorkerError::new(
                "ERR_RESULTS_EXTRACTION_FAILED",
                "rfem.dynamic_results.extract failed without error details",
            )
        });
        return Err(RfemWorkflowError::OperationFailed {
            code: err.code,
            message: err.message,
        });
    }

    let raw = outcome.data.unwrap_or_default();
    let env_mock_mode = std::env::var("CEMP_TEST_MOCK_SOLVER").ok().as_deref() == Some("1");
    let execution_mode = raw["execution_mode"]
        .as_str()
        .unwrap_or(if env_mock_mode { "mock" } else { "live" })
        .to_string();
    let is_fake_solver = raw["is_fake_solver"]
        .as_bool()
        .unwrap_or(env_mock_mode || execution_mode == "mock");

    let dyn_set: cemp_structural::StructuralDynamicResultSet =
        serde_json::from_value(raw["dynamic_result_set"].clone()).map_err(|e| {
            RfemWorkflowError::Serialization(format!(
                "Worker dynamic_result_set failed strict typed deserialization: {e}"
            ))
        })?;

    let rev_u64 = revision.parse::<u64>().ok();
    let bundle = cemp_structural::StructuralDynamicResultBundle::build_si(
        dyn_set,
        Some(project_id.to_string()),
        rev_u64,
        Some(results_plan_hash.clone()),
    )
    .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;

    if let Some(parent) = safe_out_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            RfemWorkflowError::WorkerRuntime(format!(
                "Failed to create parent dir for '{}': {e}",
                output_path
            ))
        })?;
    }
    let verified_target =
        cemp_project::manifest::resolve_safe_workspace_path(workspace, &output_path)
            .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    let json_bytes = serde_json::to_vec_pretty(&bundle)
        .map_err(|e| RfemWorkflowError::Serialization(e.to_string()))?;
    let file_sha256 = hex::encode(sha2::Sha256::digest(&json_bytes));
    cemp_project::write_file_atomically(&verified_target, &json_bytes).map_err(|e| {
        RfemWorkflowError::WorkerRuntime(format!("Failed to write dynamic bundle: {e}"))
    })?;

    let readback_bytes = std::fs::read(&verified_target).map_err(|e| {
        RfemWorkflowError::VerificationFailed(format!("Failed readback of '{}': {e}", output_path))
    })?;
    let readback_sha256 = hex::encode(sha2::Sha256::digest(&readback_bytes));
    if readback_sha256 != file_sha256 {
        return Err(RfemWorkflowError::VerificationFailed(format!(
            "Dynamic result SHA-256 readback mismatch for '{}'",
            output_path
        )));
    }
    let manifest_registered = cemp_project::ArtifactManifest::register_artifact_with_lock(
        workspace,
        &output_path,
        cemp_project::ArtifactType::AnalysisResultJson,
    )
    .map_err(|e| {
        RfemWorkflowError::VerificationFailed(format!(
            "Failed to register dynamic result bundle in manifest.json: {e}"
        ))
    })?;

    Ok(RfemDynamicResultsExtractReport {
        status: "DYNAMIC_RESULTS_EXTRACTED_VERIFIED".to_string(),
        verification_level: "WorkflowVerified".to_string(),
        execution_mode,
        operation_id,
        correlation_id,
        results_plan_hash,
        model_name: raw["model_name"]
            .as_str()
            .unwrap_or(target_name)
            .to_string(),
        rfem_model_id: raw["rfem_model_id"]
            .as_str()
            .map(ToString::to_string)
            .or(expected_guid_opt),
        has_results: raw["has_results"].as_bool().unwrap_or(true),
        output_path,
        persisted_bytes: readback_bytes.len() as u64,
        file_sha256,
        readback_sha256,
        readback_verified: true,
        manifest_registered,
        bundle,
        core_requests_consumed: raw["core_requests_consumed"].as_u64().unwrap_or(0) as u32,
        service_requests_consumed: raw["service_requests_consumed"].as_u64().unwrap_or(0) as u32,
        dlubal_subscription_requests_before: raw["dlubal_subscription_requests_before"].as_i64(),
        dlubal_subscription_requests_after: raw["dlubal_subscription_requests_after"].as_i64(),
        dlubal_subscription_counter_delta: raw["dlubal_subscription_counter_delta"].as_i64(),
        elapsed_ms,
        is_fake_solver,
    })
}

fn validate_rfem_export_format(raw: &str) -> Result<String, RfemWorkflowError> {
    let fmt = raw.trim().to_ascii_lowercase();
    match fmt.as_str() {
        "ifc" | "gltf" | "glb" | "csv" | "xlsx" | "printout_pdf" | "printout_html"
        | "printout_rtf" => Ok(fmt),
        "dxf" => Err(RfemWorkflowError::ModelValidation(
            "DXF native RFEM export is unsupported by Dlubal gRPC 2.16.6 (DxfExportAttributes absent); use CEMP AutoCAD/DXF tools or IFC/glTF export.".to_string(),
        )),
        _ => Err(RfemWorkflowError::ModelValidation(format!(
            "Unsupported RFEM export_format '{raw}'. Supported: ifc, gltf, glb, csv, xlsx, printout_pdf, printout_html, printout_rtf."
        ))),
    }
}

/// Orchestrates `cemp_rfem_export_preview` (0 Core quota cost, generates `export-` HMAC approval token).
pub fn preview_rfem_export_workflow(
    workspace: &Path,
    params: &RfemExportPreviewParams,
) -> Result<RfemExportPreviewReport, RfemWorkflowError> {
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

    let export_format = validate_rfem_export_format(&params.export_format)?;
    let output_path = cemp_project::manifest::normalize_rel_path_str(params.output_path.trim())
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    let safe_path = cemp_project::manifest::resolve_safe_workspace_path(workspace, &output_path)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    if safe_path.is_dir() {
        return Err(RfemWorkflowError::ModelValidation(format!(
            "Export output_path '{output_path}' points to a directory."
        )));
    }

    let project_id = params.project_id.as_deref().unwrap_or("DEFAULT").trim();
    let revision = params.revision.as_deref().unwrap_or("1").trim();
    let host = params.host.as_deref().unwrap_or("127.0.0.1");
    let port = params.port.unwrap_or(9000);
    let endpoint = format!("{host}:{port}");
    let expected_model_id = params
        .expected_model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());
    let printout_report_no = params.printout_report_no.unwrap_or(1);

    let export_plan_hash = compute_canonical_export_plan_hash(
        target_name,
        expected_model_id.as_deref(),
        &export_format,
        &output_path,
        printout_report_no,
        params.table_type.as_deref(),
        project_id,
        revision,
        &endpoint,
    )
    .map_err(RfemWorkflowError::Serialization)?;

    let approval_token = RfemExportApprovalToken::generate(
        &export_plan_hash,
        target_name,
        expected_model_id.as_deref(),
        &export_format,
        &output_path,
        project_id,
        revision,
        &endpoint,
        900,
    )
    .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    Ok(RfemExportPreviewReport {
        target_model_name: target_name.to_string(),
        expected_model_id,
        export_format,
        output_path,
        printout_report_no,
        table_type: params.table_type.clone(),
        project_id: project_id.to_string(),
        revision: revision.to_string(),
        validation_passed: true,
        diagnostics: Vec::new(),
        export_plan_hash,
        approval_token,
    })
}

/// Orchestrates `cemp_rfem_export_apply` on an ephemeral `WorkerRuntime`.
pub async fn apply_rfem_export_workflow(
    workspace: &Path,
    params: &RfemExportApplyParams,
) -> Result<RfemExportApplyReport, RfemWorkflowError> {
    apply_rfem_export_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_rfem_export_apply` on a persistent server-scoped `WorkerRuntime`.
pub async fn apply_rfem_export_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &RfemExportApplyParams,
) -> Result<RfemExportApplyReport, RfemWorkflowError> {
    apply_rfem_export_workflow_inner(workspace, Some(slot), params).await
}

async fn apply_rfem_export_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    params: &RfemExportApplyParams,
) -> Result<RfemExportApplyReport, RfemWorkflowError> {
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

    let export_format = validate_rfem_export_format(&params.export_format)?;
    let output_path = cemp_project::manifest::normalize_rel_path_str(params.output_path.trim())
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    let safe_out = cemp_project::manifest::resolve_safe_workspace_path(workspace, &output_path)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;
    if safe_out.is_dir() {
        return Err(RfemWorkflowError::ModelValidation(format!(
            "Export output_path '{output_path}' points to a directory."
        )));
    }
    if let Some(parent) = safe_out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            RfemWorkflowError::WorkerRuntime(format!(
                "Failed to create parent dir for '{output_path}': {e}"
            ))
        })?;
    }
    let abs_out = cemp_project::manifest::resolve_safe_workspace_path(workspace, &output_path)
        .map_err(|e| RfemWorkflowError::ModelValidation(e.to_string()))?;

    let project_id = params.project_id.as_deref().unwrap_or("DEFAULT").trim();
    let revision = params.revision.as_deref().unwrap_or("1").trim();
    let host = params.host.as_deref().unwrap_or("127.0.0.1");
    let port = params.port.unwrap_or(9000);
    let endpoint = format!("{host}:{port}");
    let expected_guid_opt = params
        .expected_model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());
    let printout_report_no = params.printout_report_no.unwrap_or(1);

    let export_plan_hash = compute_canonical_export_plan_hash(
        target_name,
        expected_guid_opt.as_deref(),
        &export_format,
        &output_path,
        printout_report_no,
        params.table_type.as_deref(),
        project_id,
        revision,
        &endpoint,
    )
    .map_err(RfemWorkflowError::Serialization)?;

    params
        .approval_token
        .verify(
            &export_plan_hash,
            target_name,
            expected_guid_opt.as_deref(),
            &export_format,
            &output_path,
            project_id,
            revision,
            &endpoint,
        )
        .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    ApprovalLedger::consume_nonce(Some(workspace), &params.approval_token.nonce)
        .map_err(RfemWorkflowError::InvalidApprovalToken)?;

    let python_exe = locate_rfem_python_exe().ok_or(RfemWorkflowError::PythonExecutableNotFound)?;
    let worker_script =
        locate_rfem_worker_script().ok_or(RfemWorkflowError::WorkerScriptNotFound)?;
    let mut runtime = acquire_rfem_runtime(workspace, &python_exe, &worker_script, slot).await?;

    let payload = serde_json::json!({
        "host": host,
        "port": port,
        "target_model_name": target_name,
        "expected_model_id": expected_guid_opt,
        "export_format": export_format,
        "output_path": abs_out.to_string_lossy(),
        "printout_report_no": printout_report_no,
        "table_type": params.table_type,
    });

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: RFEM_WORKER_ID.to_string(),
            operation_id: format!("op-rfem-export-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_RFEM_MODEL_EXPORT.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::DeliverableExport,
                approved: true,
                approval_reference: Some(params.approval_token.nonce.clone()),
            },
            timeout_ms: 120_000,
            payload,
        })
        .await
        .map_err(|e| RfemWorkflowError::WorkerRuntime(e.to_string()))?;

    runtime
        .finish_ephemeral(RFEM_WORKER_ID, "export completed")
        .await;

    if outcome.state != OperationState::Succeeded {
        let err = outcome.error.unwrap_or_else(|| {
            cemp_adapter_api::StructuredWorkerError::new(
                "ERR_EXPORT_FAILED",
                "rfem.model.export failed without details",
            )
        });
        return Err(RfemWorkflowError::OperationFailed {
            code: err.code,
            message: err.message,
        });
    }

    let raw = outcome.data.unwrap_or_default();
    let read_bytes = std::fs::read(&abs_out).map_err(|e| {
        RfemWorkflowError::VerificationFailed(format!(
            "Exported file missing at '{output_path}': {e}"
        ))
    })?;
    let file_sha256 = hex::encode(sha2::Sha256::digest(&read_bytes));
    let artifact_type = match export_format.as_str() {
        "printout_pdf" => cemp_project::ArtifactType::ReportPdf,
        "xlsx" => cemp_project::ArtifactType::ScheduleXlsx,
        _ => cemp_project::ArtifactType::Other,
    };
    let manifest_registered = cemp_project::ArtifactManifest::register_artifact_with_lock(
        workspace,
        &output_path,
        artifact_type,
    )
    .map_err(|e| {
        RfemWorkflowError::VerificationFailed(format!(
            "Failed to register exported file in manifest.json: {e}"
        ))
    })?;

    let env_mock_mode = std::env::var("CEMP_TEST_MOCK_SOLVER").ok().as_deref() == Some("1")
        || std::env::var("CEMP_TEST_MOCK_MODEL_EXPORT").ok().as_deref() == Some("1");
    let execution_mode = raw["execution_mode"]
        .as_str()
        .unwrap_or(if env_mock_mode { "mock" } else { "live" })
        .to_string();
    let is_fake_solver = raw["is_fake_solver"]
        .as_bool()
        .unwrap_or(env_mock_mode || execution_mode == "mock");

    Ok(RfemExportApplyReport {
        status: "EXPORT_COMPLETED".to_string(),
        execution_mode,
        model_name: raw["model_name"]
            .as_str()
            .unwrap_or(target_name)
            .to_string(),
        rfem_model_id: raw["rfem_model_id"]
            .as_str()
            .map(ToString::to_string)
            .or(expected_guid_opt),
        export_format,
        output_path,
        persisted_bytes: read_bytes.len() as u64,
        file_sha256,
        manifest_registered,
        core_requests_consumed: raw["core_requests_consumed"].as_u64().unwrap_or(0) as u32,
        service_requests_consumed: raw["service_requests_consumed"].as_u64().unwrap_or(0) as u32,
        is_fake_solver,
    })
}
