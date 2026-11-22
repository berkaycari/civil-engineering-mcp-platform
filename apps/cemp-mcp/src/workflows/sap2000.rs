//! MCP workflow handlers for CSI SAP2000 offline contract & live COM probe (H6.4).

use crate::workers::audit::WorkerAuditLog;
use crate::workers::registry::WorkerRegistry;
use crate::workers::runtime::{
    acquire_scoped_runtime, PersistentWorkerSlot, ScopedWorkerRuntime, WorkerExecutionRequest,
    WorkerRuntime,
};
use crate::workers::sap2000::{
    build_sap2000_worker_spec, locate_sap2000_worker_exe, Sap2000AnalysisLedger,
    CAP_SAP2000_ANALYSIS_PREVIEW, CAP_SAP2000_ANALYSIS_RECONCILE, CAP_SAP2000_ANALYSIS_RUN,
    CAP_SAP2000_HEALTH, CAP_SAP2000_MODEL_INSPECT, CAP_SAP2000_RESULTS_EXTRACT,
    CAP_SAP2000_RESULTS_PREVIEW, SAP2000_WORKER_ID,
};
use cemp_adapter_api::{OperationContext, OperationState, PermissionContext, PermissionScope};
use cemp_project::security::SignedApprovalToken;
use cemp_structural::{Sap2000UnitPreset, SolverExecutionEvidence, SolverLifecycleState};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000HealthParams {
    #[serde(default)]
    pub include_com_probe: bool,
    /// When `true`, attempts read-only COM ROT attach (`GetObject` / `GetObjectProcess`) to an already-running SAP2000 instance.
    #[serde(default)]
    pub attach_to_running: bool,
    /// Optional explicit `SAP2000.exe` process ID when `attach_to_running` is `true`.
    #[serde(default)]
    pub process_id: Option<i32>,
    /// Verifies `Helper.GetOAPIVersionNumber()` on the STA COM dispatcher without launching SAP2000.
    #[serde(default = "default_true")]
    pub verify_oapi_version: bool,
    /// Must be explicitly `true` to enable offline mock contract mode (`is_mock_data: true`).
    #[serde(default)]
    pub allow_mock_host: bool,
}

impl Default for Sap2000HealthParams {
    fn default() -> Self {
        Self {
            include_com_probe: false,
            attach_to_running: false,
            process_id: None,
            verify_oapi_version: true,
            allow_mock_host: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ModelInspectParams {
    pub model_file: String,
    #[serde(default = "default_unit_preset")]
    pub unit_preset: Sap2000UnitPreset,
    /// When `true`, attaches read-only to a running SAP2000 instance instead of launching an isolated scratch instance.
    #[serde(default)]
    pub attach_to_running: bool,
    /// Optional explicit `SAP2000.exe` process ID when `attach_to_running` is `true`.
    #[serde(default)]
    pub process_id: Option<i32>,
    /// Extracts complete geometry/materials/sections/loads and maps to SI `ExtendedStructuralModel`.
    #[serde(default = "default_true")]
    pub include_model_data: bool,
    #[serde(default)]
    pub allow_mock_host: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000AnalysisPreviewParams {
    pub model_file: String,
    #[serde(default)]
    pub load_cases: Option<Vec<String>>,
    #[serde(default)]
    pub allow_mock_host: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000AnalysisRunParams {
    pub model_file: String,
    #[serde(default)]
    pub load_cases: Option<Vec<String>>,
    #[serde(default)]
    pub allow_unlock_before_run: bool,
    #[serde(default)]
    pub approved: bool,
    pub approval_token: String,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub allow_mock_host: bool,
    /// Test-only deterministic timeout injection flag for reconciliation testing.
    #[serde(default)]
    pub simulate_timeout: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000AnalysisReconcileParams {
    pub model_file: String,
    #[serde(default)]
    pub target_cases: Option<Vec<String>>,
    #[serde(default)]
    pub allow_mock_host: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ResultsPreviewParams {
    pub model_file: String,
    #[serde(default)]
    pub load_cases: Option<Vec<String>>,
    #[serde(default)]
    pub load_combos: Option<Vec<String>>,
    #[serde(default = "default_unit_preset")]
    pub unit_preset: Sap2000UnitPreset,
    #[serde(default)]
    pub expected_sdb_sha256: Option<String>,
    #[serde(default)]
    pub allow_mock_host: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ResultsExtractParams {
    pub model_file: String,
    #[serde(default)]
    pub load_cases: Option<Vec<String>>,
    #[serde(default)]
    pub load_combos: Option<Vec<String>>,
    #[serde(default = "default_unit_preset")]
    pub unit_preset: Sap2000UnitPreset,
    #[serde(default)]
    pub include_mode_shapes: bool,
    #[serde(default = "default_true")]
    pub include_database_tables_cross_check: bool,
    #[serde(default)]
    pub expected_sdb_sha256: Option<String>,
    #[serde(default)]
    pub output_bundle_path: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_revision: Option<u64>,
    #[serde(default)]
    pub name_map: Option<cemp_structural::Sap2000NameMap>,
    #[serde(default)]
    pub target_group: Option<String>,
    #[serde(default)]
    pub allow_mock_host: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000AnalysisProvenanceParams {
    pub model_file: String,
    pub analysis_id: String,
    pub result_bundle_path: String,
    pub result_bundle_sha256: String,
    #[serde(default)]
    pub solver_version: Option<String>,
    #[serde(default)]
    pub api_version: Option<String>,
    #[serde(default)]
    pub model_sha256: Option<String>,
    #[serde(default)]
    pub load_case_ids: Vec<u32>,
    #[serde(default)]
    pub load_combination_ids: Vec<u32>,
    #[serde(default)]
    pub analysis_type: Option<String>,
}

const fn default_unit_preset() -> Sap2000UnitPreset {
    Sap2000UnitPreset::KnMeterC
}

const fn default_true() -> bool {
    true
}

fn create_sap2000_worker_runtime(
    workspace: &Path,
    worker_exe: &Path,
    allow_mock_host: bool,
) -> Result<WorkerRuntime, String> {
    let exe_dir = worker_exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| workspace.to_path_buf());
    let audit = WorkerAuditLog::new(256);
    let mut registry = WorkerRegistry::new(vec![exe_dir], vec![workspace.to_path_buf()], audit)
        .map_err(|e| format!("Failed to initialize SAP2000 worker registry: {e}"))?;
    registry
        .register(build_sap2000_worker_spec(
            worker_exe,
            workspace,
            allow_mock_host,
        ))
        .map_err(|e| format!("Failed to register SAP2000 worker spec: {e}"))?;
    Ok(WorkerRuntime::new(registry, Some(workspace.to_path_buf())))
}

async fn acquire_sap2000_runtime<'a>(
    workspace: &Path,
    slot: &'a PersistentWorkerSlot,
    allow_mock_host: bool,
) -> Result<(ScopedWorkerRuntime<'a>, std::path::PathBuf), String> {
    let worker_exe = locate_sap2000_worker_exe().ok_or_else(|| {
        "BLOCKED (SAP2000 worker binary not found): Build workers/sap2000-dotnet/Cemp.Sap2000.sln first."
            .to_string()
    })?;
    let mode_tag = if allow_mock_host { "mock" } else { "live" };
    let fingerprint = vec![
        workspace.to_path_buf(),
        worker_exe.clone(),
        std::path::PathBuf::from(mode_tag),
    ];
    let runtime = acquire_scoped_runtime(
        Some(slot),
        SAP2000_WORKER_ID,
        fingerprint,
        || create_sap2000_worker_runtime(workspace, &worker_exe, allow_mock_host),
        |e| format!("Failed to acquire SAP2000 worker runtime: {e}"),
    )
    .await?;
    Ok((runtime, worker_exe))
}

async fn run_sap2000_capability(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    allow_mock_host: bool,
    capability_id: &str,
    scope: PermissionScope,
    payload: Value,
) -> Result<Value, String> {
    run_sap2000_capability_ext(
        workspace,
        slot,
        allow_mock_host,
        capability_id,
        scope,
        false,
        None,
        60_000,
        payload,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_sap2000_capability_ext(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    allow_mock_host: bool,
    capability_id: &str,
    scope: PermissionScope,
    approved: bool,
    approval_reference: Option<String>,
    timeout_ms: u64,
    payload: Value,
) -> Result<Value, String> {
    let (mut runtime, _) = acquire_sap2000_runtime(workspace, slot, allow_mock_host).await?;
    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: SAP2000_WORKER_ID.to_string(),
            operation_id: format!("op-sap2000-{}", uuid::Uuid::new_v4()),
            capability_id: capability_id.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: scope,
                approved,
                approval_reference,
            },
            timeout_ms,
            payload,
        })
        .await
        .map_err(|e| format!("SAP2000 worker execution failed: {e}"))?;

    runtime
        .finish_ephemeral(SAP2000_WORKER_ID, "sap2000 operation complete")
        .await;

    if outcome.state != OperationState::Succeeded {
        let msg = outcome
            .error
            .map(|err| format!("{}: {}", err.code, err.message))
            .unwrap_or_else(|| "SAP2000 worker operation failed.".to_string());
        return Err(msg);
    }

    outcome
        .data
        .ok_or_else(|| "SAP2000 worker returned empty data.".to_string())
}

pub async fn handle_sap2000_health_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000HealthParams,
) -> Result<Value, String> {
    run_sap2000_capability(
        workspace,
        slot,
        params.allow_mock_host,
        CAP_SAP2000_HEALTH,
        PermissionScope::ReadOnly,
        json!({
            "include_com_probe": params.include_com_probe,
            "attach_to_running": params.attach_to_running,
            "process_id": params.process_id,
            "verify_oapi_version": params.verify_oapi_version,
        }),
    )
    .await
}

pub async fn handle_sap2000_model_inspect_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000ModelInspectParams,
) -> Result<Value, String> {
    let unit_str = serde_json::to_value(params.unit_preset)
        .map_err(|e| e.to_string())?
        .as_str()
        .unwrap_or("kn_meter_c")
        .to_string();
    let resolved_model_file = if !params.allow_mock_host && !params.attach_to_running {
        let safe =
            cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.model_file)
                .map_err(|e| format!("Invalid SAP2000 model_file '{}': {e}", params.model_file))?;
        safe.to_string_lossy().to_string()
    } else {
        params.model_file.clone()
    };
    let mut raw = run_sap2000_capability_ext(
        workspace,
        slot,
        params.allow_mock_host,
        CAP_SAP2000_MODEL_INSPECT,
        PermissionScope::ReadOnly,
        false,
        None,
        180_000,
        json!({
            "model_file": resolved_model_file,
            "unit_preset": unit_str,
            "attach_to_running": params.attach_to_running,
            "process_id": params.process_id,
            "include_model_data": params.include_model_data,
        }),
    )
    .await?;

    if params.include_model_data {
        if let Some(snapshot_val) = raw.get("model_snapshot").cloned().filter(|v| !v.is_null()) {
            let snapshot: cemp_structural::Sap2000RawModelSnapshot =
                serde_json::from_value(snapshot_val)
                    .map_err(|e| format!("Failed to deserialize SAP2000 model_snapshot: {e}"))?;
            let model_file_name = raw
                .get("model_file")
                .and_then(|v| v.as_str())
                .unwrap_or(&params.model_file);
            let version_hint = raw.get("program_version").and_then(|v| v.as_str());
            let is_mock = raw
                .get("is_mock_data")
                .and_then(|v| v.as_bool())
                .unwrap_or(params.allow_mock_host);
            let mapped = cemp_structural::map_sap2000_snapshot_to_extended_model(
                model_file_name,
                version_hint,
                is_mock,
                &snapshot,
            )?;
            if let Some(obj) = raw.as_object_mut() {
                obj.insert(
                    "extended_model".to_string(),
                    serde_json::to_value(&mapped.extended_model).map_err(|e| e.to_string())?,
                );
                obj.insert(
                    "extended_model_summary".to_string(),
                    serde_json::to_value(mapped.extended_model.summary())
                        .map_err(|e| e.to_string())?,
                );
                obj.insert(
                    "sap2000_metadata".to_string(),
                    serde_json::to_value(&mapped.sap2000_metadata).map_err(|e| e.to_string())?,
                );
                obj.insert(
                    "name_map".to_string(),
                    serde_json::to_value(&mapped.name_map).map_err(|e| e.to_string())?,
                );
                obj.insert(
                    "unsupported_entities".to_string(),
                    serde_json::to_value(&mapped.unsupported_entities)
                        .map_err(|e| e.to_string())?,
                );
                if let Some(cross_check) = &mapped.database_tables_cross_check {
                    obj.insert(
                        "database_tables_cross_check".to_string(),
                        serde_json::to_value(cross_check).map_err(|e| e.to_string())?,
                    );
                }
            }
        }
    }

    Ok(raw)
}

fn compute_file_sha256_hex(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Failed to read SAP2000 file '{}': {e}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

fn compute_analysis_plan_hash(
    resolved_model_file: &str,
    sdb_sha256_before: Option<&str>,
    load_cases: Option<&[String]>,
) -> String {
    let mut normalized_cases: Vec<String> = load_cases
        .unwrap_or(&[])
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    normalized_cases.sort();
    normalized_cases.dedup();
    let canonical = serde_json::json!({
        "model_file": resolved_model_file,
        "sdb_sha256_before": sdb_sha256_before,
        "load_cases": normalized_cases,
    })
    .to_string();
    format!("{:x}", Sha256::digest(canonical.as_bytes()))
}

const SAP2000_ANALYSIS_TOKEN_DOMAIN: &str = "sap2000.analysis.run.v1";

pub async fn handle_sap2000_analysis_preview_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000AnalysisPreviewParams,
) -> Result<Value, String> {
    let (resolved_model_file, sdb_sha_before) = if !params.allow_mock_host {
        let safe =
            cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.model_file)
                .map_err(|e| format!("Invalid SAP2000 model_file '{}': {e}", params.model_file))?;
        let sha = compute_file_sha256_hex(&safe)?;
        (safe.to_string_lossy().to_string(), Some(sha))
    } else {
        (params.model_file.clone(), None)
    };

    let mut raw = run_sap2000_capability_ext(
        workspace,
        slot,
        params.allow_mock_host,
        CAP_SAP2000_ANALYSIS_PREVIEW,
        PermissionScope::ReadOnly,
        false,
        None,
        120_000,
        json!({
            "model_file": resolved_model_file,
            "load_cases": params.load_cases,
            "dry_run": true,
        }),
    )
    .await?;

    let plan_hash = compute_analysis_plan_hash(
        &resolved_model_file,
        sdb_sha_before.as_deref(),
        params.load_cases.as_deref(),
    );
    let approval_token =
        SignedApprovalToken::issue(SAP2000_ANALYSIS_TOKEN_DOMAIN, &plan_hash, None, None, 900)?;

    if let Some(obj) = raw.as_object_mut() {
        obj.insert("analysis_plan_hash".to_string(), json!(plan_hash));
        obj.insert("approval_token".to_string(), json!(approval_token));
        obj.insert("approval_required".to_string(), json!(true));
    }
    Ok(raw)
}

pub async fn handle_sap2000_analysis_run_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000AnalysisRunParams,
) -> Result<Value, String> {
    if !params.approved {
        return Err(
            "BLOCKED (approval_required): cemp_sap2000_analysis_run requires approved=true and a single-use HMAC approval_token from cemp_sap2000_analysis_preview."
                .to_string(),
        );
    }

    let (resolved_model_file, sdb_sha_before) = if !params.allow_mock_host {
        let safe =
            cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.model_file)
                .map_err(|e| format!("Invalid SAP2000 model_file '{}': {e}", params.model_file))?;
        let sha = compute_file_sha256_hex(&safe)?;
        (safe.to_string_lossy().to_string(), Some(sha))
    } else {
        (params.model_file.clone(), None)
    };

    let plan_hash = compute_analysis_plan_hash(
        &resolved_model_file,
        sdb_sha_before.as_deref(),
        params.load_cases.as_deref(),
    );
    let token_payload = SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.approval_token,
        SAP2000_ANALYSIS_TOKEN_DOMAIN,
        &plan_hash,
        None,
        None,
    )?;

    let operation_id = format!("op-sap2000-run-{}", uuid::Uuid::new_v4());
    Sap2000AnalysisLedger::begin_operation(
        workspace,
        &resolved_model_file,
        &operation_id,
        &plan_hash,
        sdb_sha_before.as_deref(),
    )?;

    if params.simulate_timeout {
        let msg = "RECONCILIATION_REQUIRED: Simulated solver timeout occurred during SAP2000 RunAnalysis; retry is blocked until cemp_sap2000_analysis_reconcile runs.";
        Sap2000AnalysisLedger::mark_terminal(
            workspace,
            &resolved_model_file,
            &operation_id,
            SolverLifecycleState::TimedOut,
            true,
            None,
            msg,
        )?;
        return Err(msg.to_string());
    }

    let timeout_ms = params
        .timeout_ms
        .unwrap_or(300_000)
        .clamp(10_000, 1_800_000);
    let run_res = run_sap2000_capability_ext(
        workspace,
        slot,
        params.allow_mock_host,
        CAP_SAP2000_ANALYSIS_RUN,
        PermissionScope::MutationApply,
        true,
        Some(format!("nonce:{}", token_payload.nonce)),
        timeout_ms,
        json!({
            "model_file": resolved_model_file,
            "load_cases": params.load_cases,
            "dry_run": false,
            "allow_unlock_before_run": params.allow_unlock_before_run,
        }),
    )
    .await;

    let mut raw = match run_res {
        Ok(v) => v,
        Err(err) => {
            let is_pre_solve_block = err.contains("SAP2000_NOT_INSTALLED")
                || err.contains("SAP2000_MODEL_FILE_NOT_FOUND")
                || err.contains("SAP2000_LOAD_CASE_NOT_FOUND")
                || err.contains("SAP2000_MODEL_LOCKED")
                || err.contains("SAP2000_NO_CASES_SELECTED");
            let state = if is_pre_solve_block {
                SolverLifecycleState::Failed
            } else {
                SolverLifecycleState::TimedOut
            };
            let _ = Sap2000AnalysisLedger::mark_terminal(
                workspace,
                &resolved_model_file,
                &operation_id,
                state,
                !is_pre_solve_block,
                None,
                &err,
            );
            return Err(err);
        }
    };

    let is_locked = raw["is_locked"].as_bool().unwrap_or(false);
    if !is_locked {
        let msg = "SAP2000_MODEL_NOT_LOCKED_AFTER_SOLVE: Solver completed but model is not locked.";
        let _ = Sap2000AnalysisLedger::mark_terminal(
            workspace,
            &resolved_model_file,
            &operation_id,
            SolverLifecycleState::TimedOut,
            true,
            None,
            msg,
        );
        return Err(msg.to_string());
    }

    let sdb_sha_after = raw["sdb_sha256_after"]
        .as_str()
        .map(ToString::to_string)
        .or_else(|| sdb_sha_before.clone())
        .unwrap_or_else(|| plan_hash.clone());

    Sap2000AnalysisLedger::mark_terminal(
        workspace,
        &resolved_model_file,
        &operation_id,
        SolverLifecycleState::Completed,
        false,
        Some(&sdb_sha_after),
        "SAP2000 analysis completed and model locked.",
    )?;

    let evidence = SolverExecutionEvidence {
        solver_run_id: operation_id,
        application: "CSI SAP2000".to_string(),
        application_version: raw["program_version"].as_str().map(ToString::to_string),
        lifecycle_state: SolverLifecycleState::Completed,
        is_fake_solver: raw["is_mock_data"].as_bool().unwrap_or(true),
        has_results: is_locked,
        solved_model_sha256: sdb_sha_after,
        result_bundle_sha256: None,
        result_archive_path: None,
        manifest_integrity_valid: None,
        manifest_freshness_current: None,
        executed_at_utc: None,
    };

    if let Some(obj) = raw.as_object_mut() {
        obj.insert("analysis_plan_hash".to_string(), json!(plan_hash));
        obj.insert(
            "solver_execution_evidence".to_string(),
            serde_json::to_value(&evidence).map_err(|e| e.to_string())?,
        );
    }

    Ok(raw)
}

pub async fn handle_sap2000_analysis_reconcile_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000AnalysisReconcileParams,
) -> Result<Value, String> {
    let resolved_model_file = if !params.allow_mock_host {
        let safe =
            cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.model_file)
                .map_err(|e| format!("Invalid SAP2000 model_file '{}': {e}", params.model_file))?;
        safe.to_string_lossy().to_string()
    } else {
        params.model_file.clone()
    };

    let mut raw = run_sap2000_capability_ext(
        workspace,
        slot,
        params.allow_mock_host,
        CAP_SAP2000_ANALYSIS_RECONCILE,
        PermissionScope::ReadOnly,
        false,
        None,
        120_000,
        json!({
            "model_file": resolved_model_file,
            "target_cases": params.target_cases,
        }),
    )
    .await?;

    let outcome = raw["reconciled_outcome"]
        .as_str()
        .unwrap_or("NOT_RUN_OR_FAILED");
    let sdb_sha = raw["sdb_sha256_current"].as_str();
    let detail = raw["detail"].as_str().unwrap_or("reconciled");
    let ledger_record = Sap2000AnalysisLedger::resolve_by_reconciliation(
        workspace,
        &resolved_model_file,
        outcome,
        sdb_sha,
        detail,
    )?;

    if let Some(obj) = raw.as_object_mut() {
        obj.insert(
            "ledger_reconciled".to_string(),
            json!(ledger_record.is_some()),
        );
    }
    Ok(raw)
}

pub async fn handle_sap2000_results_preview_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000ResultsPreviewParams,
) -> Result<Value, String> {
    let unit_str = serde_json::to_value(params.unit_preset)
        .map_err(|e| e.to_string())?
        .as_str()
        .unwrap_or("kn_meter_c")
        .to_string();
    let resolved_model_file = if !params.allow_mock_host {
        let safe =
            cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.model_file)
                .map_err(|e| format!("Invalid SAP2000 model_file '{}': {e}", params.model_file))?;
        safe.to_string_lossy().to_string()
    } else {
        params.model_file.clone()
    };

    run_sap2000_capability_ext(
        workspace,
        slot,
        params.allow_mock_host,
        CAP_SAP2000_RESULTS_PREVIEW,
        PermissionScope::ReadOnly,
        false,
        None,
        120_000,
        json!({
            "model_file": resolved_model_file,
            "load_cases": params.load_cases,
            "load_combos": params.load_combos,
            "unit_preset": unit_str,
            "expected_sdb_sha256": params.expected_sdb_sha256,
            "dry_run": true,
        }),
    )
    .await
}

pub async fn handle_sap2000_results_extract_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000ResultsExtractParams,
) -> Result<Value, String> {
    let unit_str = serde_json::to_value(params.unit_preset)
        .map_err(|e| e.to_string())?
        .as_str()
        .unwrap_or("kn_meter_c")
        .to_string();

    let resolved_model_file = if !params.allow_mock_host {
        let safe =
            cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.model_file)
                .map_err(|e| format!("Invalid SAP2000 model_file '{}': {e}", params.model_file))?;
        safe.to_string_lossy().to_string()
    } else {
        params.model_file.clone()
    };

    let expected_sha = params.expected_sdb_sha256.clone().or_else(|| {
        Sap2000AnalysisLedger::get_record(workspace, &resolved_model_file)
            .ok()
            .flatten()
            .and_then(|r| r.sdb_sha256_after)
    });

    let mut raw = run_sap2000_capability_ext(
        workspace,
        slot,
        params.allow_mock_host,
        CAP_SAP2000_RESULTS_EXTRACT,
        PermissionScope::ReadOnly,
        false,
        None,
        180_000,
        json!({
            "model_file": resolved_model_file,
            "load_cases": params.load_cases,
            "load_combos": params.load_combos,
            "unit_preset": unit_str,
            "include_mode_shapes": params.include_mode_shapes,
            "include_database_tables_cross_check": params.include_database_tables_cross_check,
            "expected_sdb_sha256": expected_sha,
            "target_group": params.target_group,
            "dry_run": false,
        }),
    )
    .await?;

    let raw_snapshot = cemp_structural::Sap2000RawResultsSnapshot {
        model_file: raw["model_file"]
            .as_str()
            .unwrap_or(&params.model_file)
            .to_string(),
        present_eunits_code: raw["present_eunits_code"]
            .as_i64()
            .unwrap_or(params.unit_preset.sap2000_eunits_code() as i64)
            as i32,
        program_version: raw["program_version"].as_str().map(ToString::to_string),
        oapi_version: raw["oapi_version"].as_f64(),
        joint_displ_rows: serde_json::from_value(
            raw.get("joint_displ_rows")
                .cloned()
                .unwrap_or_else(|| json!([])),
        )
        .map_err(|e| format!("Invalid joint_displ_rows: {e}"))?,
        joint_react_rows: serde_json::from_value(
            raw.get("joint_react_rows")
                .cloned()
                .unwrap_or_else(|| json!([])),
        )
        .map_err(|e| format!("Invalid joint_react_rows: {e}"))?,
        base_react_rows: serde_json::from_value(
            raw.get("base_react_rows")
                .cloned()
                .unwrap_or_else(|| json!([])),
        )
        .map_err(|e| format!("Invalid base_react_rows: {e}"))?,
        frame_force_rows: serde_json::from_value(
            raw.get("frame_force_rows")
                .cloned()
                .unwrap_or_else(|| json!([])),
        )
        .map_err(|e| format!("Invalid frame_force_rows: {e}"))?,
        area_force_rows: serde_json::from_value(
            raw.get("area_force_rows")
                .cloned()
                .unwrap_or_else(|| json!([])),
        )
        .map_err(|e| format!("Invalid area_force_rows: {e}"))?,
        modal_period_rows: serde_json::from_value(
            raw.get("modal_period_rows")
                .cloned()
                .unwrap_or_else(|| json!([])),
        )
        .map_err(|e| format!("Invalid modal_period_rows: {e}"))?,
        mode_shape_rows: serde_json::from_value(
            raw.get("mode_shape_rows")
                .cloned()
                .unwrap_or_else(|| json!([])),
        )
        .map_err(|e| format!("Invalid mode_shape_rows: {e}"))?,
        joint_acc_abs_rows: serde_json::from_value(
            raw.get("joint_acc_abs_rows")
                .cloned()
                .unwrap_or_else(|| json!([])),
        )
        .map_err(|e| format!("Invalid joint_acc_abs_rows: {e}"))?,
    };

    let model_sha = raw["sdb_sha256"].as_str().map(ToString::to_string);
    let mapped = cemp_structural::map_sap2000_results_to_bundles(
        &raw_snapshot,
        params.name_map.as_ref(),
        params.project_id.clone(),
        params.project_revision,
        model_sha,
    )?;

    let mut effective_bundle_sha = mapped.result_bundle_sha256.clone();
    if let Some(ref out_rel) = params.output_bundle_path {
        let out_path = cemp_project::manifest::resolve_safe_workspace_path(workspace, out_rel)
            .map_err(|e| format!("Invalid output_bundle_path '{}': {e}", out_rel))?;
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let bytes = serde_json::to_vec_pretty(&mapped.result_bundle).map_err(|e| e.to_string())?;
        cemp_project::write_file_atomically(&out_path, &bytes)
            .map_err(|e| format!("Failed to persist SAP2000 result bundle: {e}"))?;
        let persisted: cemp_structural::StructuralResultBundle =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        effective_bundle_sha = persisted
            .canonical_sha256()
            .map_err(|e| format!("Failed to compute persisted bundle SHA-256: {e}"))?;
    }

    if let Some(obj) = raw.as_object_mut() {
        obj.insert(
            "result_bundle".to_string(),
            serde_json::to_value(&mapped.result_bundle).map_err(|e| e.to_string())?,
        );
        obj.insert(
            "result_bundle_sha256".to_string(),
            json!(effective_bundle_sha),
        );
        if let Some(dyn_bundle) = &mapped.dynamic_result_bundle {
            obj.insert(
                "dynamic_result_bundle".to_string(),
                serde_json::to_value(dyn_bundle).map_err(|e| e.to_string())?,
            );
        }
        if let Some(dyn_sha) = &mapped.dynamic_result_bundle_sha256 {
            obj.insert("dynamic_result_bundle_sha256".to_string(), json!(dyn_sha));
        }
        obj.insert(
            "reaction_convention".to_string(),
            serde_json::to_value(mapped.reaction_convention).map_err(|e| e.to_string())?,
        );
        obj.insert(
            "base_reactions_si".to_string(),
            serde_json::to_value(&mapped.base_reactions_si).map_err(|e| e.to_string())?,
        );
    }

    Ok(raw)
}

pub fn handle_sap2000_analysis_provenance(
    workspace: &Path,
    params: &Sap2000AnalysisProvenanceParams,
) -> Result<Value, String> {
    let manifest_path = workspace.join("manifest.json");
    if !manifest_path.is_file() {
        return Err("Failed to locate manifest.json in workspace.".to_string());
    }

    let bundle_path =
        cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.result_bundle_path)
            .map_err(|e| format!("Invalid result_bundle_path: {e}"))?;
    let actual_bundle_sha = compute_file_sha256_hex(&bundle_path)?;
    let bundle_bytes = std::fs::read(&bundle_path).map_err(|e| {
        format!(
            "Failed to read result bundle '{}': {e}",
            bundle_path.display()
        )
    })?;
    let parsed_bundle: cemp_structural::StructuralResultBundle =
        serde_json::from_slice(&bundle_bytes)
            .map_err(|e| format!("Result bundle JSON invalid: {e}"))?;
    let canonical_bundle_sha = parsed_bundle
        .canonical_sha256()
        .map_err(|e| format!("Failed to compute canonical bundle SHA-256: {e}"))?;
    if params.result_bundle_sha256 != canonical_bundle_sha
        && params.result_bundle_sha256 != actual_bundle_sha
    {
        return Err(format!(
            "SAP2000 result_bundle_sha256 mismatch: expected '{}', canonical='{}', file='{}'.",
            params.result_bundle_sha256, canonical_bundle_sha, actual_bundle_sha
        ));
    }

    let model_path =
        cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.model_file)
            .map_err(|e| format!("Invalid model_file: {e}"))?;
    let model_sha = match &params.model_sha256 {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => compute_file_sha256_hex(&model_path)?,
    };

    let rel_bundle = params.result_bundle_path.replace('\\', "/");
    cemp_project::ArtifactManifest::register_artifact_with_lock(
        workspace,
        &rel_bundle,
        cemp_project::ArtifactType::AnalysisResultJson,
    )
    .map_err(|e| format!("Failed to register result bundle artifact in manifest.json: {e}"))?;
    let mut manifest = cemp_project::ArtifactManifest::load_from_file(&manifest_path)
        .map_err(|e| format!("Failed to reload manifest.json: {e}"))?;

    let manifest_sha256 = manifest
        .canonical_manifest_sha256()
        .map_err(|e| format!("Failed to compute manifest canonical SHA-256: {e}"))?;

    let mut result_units = std::collections::BTreeMap::new();
    result_units.insert("length".to_string(), "m".to_string());
    result_units.insert("force".to_string(), "N".to_string());
    result_units.insert("moment".to_string(), "N*m".to_string());
    result_units.insert("angle".to_string(), "rad".to_string());

    let mut solver_extensions = std::collections::BTreeMap::new();
    solver_extensions.insert(
        "reaction_convention".to_string(),
        json!("reaction_on_structure"),
    );
    solver_extensions.insert("result_bundle_path".to_string(), json!(rel_bundle));
    solver_extensions.insert(
        "result_bundle_file_sha256".to_string(),
        json!(actual_bundle_sha),
    );

    let now_utc = chrono::Utc::now().to_rfc3339();
    let mut record = cemp_project::AnalysisProvenanceRecord {
        schema_version: cemp_project::ANALYSIS_PROVENANCE_SCHEMA_VERSION.to_string(),
        project_id: manifest.project_id.clone(),
        manifest_sha256,
        solver_name: "CSI SAP2000".to_string(),
        solver_version: params
            .solver_version
            .clone()
            .or_else(|| parsed_bundle.result_set.source.application_version.clone())
            .unwrap_or_else(|| "26.2.0".to_string()),
        api_version: params
            .api_version
            .clone()
            .or_else(|| parsed_bundle.result_set.source.api_version.clone())
            .unwrap_or_else(|| "2.006".to_string()),
        model_name: std::path::Path::new(&params.model_file)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("sap2000_model.sdb")
            .to_string(),
        model_guid: model_sha.clone(),
        model_revision: manifest.project_revision,
        model_sha256: model_sha,
        analysis_id: params.analysis_id.clone(),
        executed_at: now_utc.clone(),
        load_case_ids: params.load_case_ids.clone(),
        load_combination_ids: params.load_combination_ids.clone(),
        loading_factors: std::collections::BTreeMap::new(),
        analysis_type: params
            .analysis_type
            .clone()
            .unwrap_or_else(|| "linear_static".to_string()),
        solver_status: "completed".to_string(),
        result_units,
        result_bundle_sha256: params.result_bundle_sha256.clone(),
        source: "cemp_sap2000_results_extract".to_string(),
        created_at: now_utc,
        solver_extensions,
        record_sha256: String::new(),
    };
    record.validate_result_units().map_err(|e| e.to_string())?;
    record.record_sha256 = record.compute_record_sha256().map_err(|e| e.to_string())?;

    manifest
        .register_analysis_record(record.clone())
        .map_err(|e| format!("Failed to register analysis provenance record: {e}"))?;
    manifest
        .save_atomically(&manifest_path)
        .map_err(|e| format!("Failed to save manifest.json: {e}"))?;

    Ok(json!({
        "status": "PROVENANCE_SEALED",
        "schema_version": record.schema_version,
        "analysis_id": record.analysis_id,
        "record_sha256": record.record_sha256,
        "result_bundle_sha256": record.result_bundle_sha256,
        "manifest_registered": true,
    }))
}

/// Builds an isolated `.sdb` model on disk from a typed [`cemp_structural::Sap2000ModelBuildSpec`]
/// using `cemp.sap2000.model.apply.v1`.
pub async fn build_sap2000_scratch_model_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    model_file: &str,
    spec: &cemp_structural::Sap2000ModelBuildSpec,
    overwrite: bool,
    allow_mock_host: bool,
) -> Result<Value, String> {
    let resolved_model_file = if !allow_mock_host {
        let safe = cemp_project::manifest::resolve_safe_workspace_path(workspace, model_file)
            .map_err(|e| format!("Invalid SAP2000 model_file '{model_file}': {e}"))?;
        safe.to_string_lossy().to_string()
    } else {
        model_file.to_string()
    };

    run_sap2000_capability_ext(
        workspace,
        slot,
        allow_mock_host,
        crate::workers::sap2000::CAP_SAP2000_MODEL_APPLY,
        PermissionScope::MutationApply,
        true,
        Some("sap6_scratch_model_build".to_string()),
        180_000,
        json!({
            "model_file": resolved_model_file,
            "spec": spec,
            "dry_run": false,
            "overwrite": overwrite,
        }),
    )
    .await
}
