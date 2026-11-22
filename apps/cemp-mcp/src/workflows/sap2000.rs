//! MCP workflow handlers for CSI SAP2000 offline contract & live COM probe (H6.4).

use crate::workers::audit::WorkerAuditLog;
use crate::workers::registry::WorkerRegistry;
use crate::workers::runtime::{
    acquire_scoped_runtime, PersistentWorkerSlot, ScopedWorkerRuntime, WorkerExecutionRequest,
    WorkerRuntime,
};
use crate::workers::sap2000::{
    build_sap2000_worker_spec, locate_sap2000_worker_exe, CAP_SAP2000_ANALYSIS_RUN,
    CAP_SAP2000_HEALTH, CAP_SAP2000_MODEL_INSPECT, CAP_SAP2000_RESULTS_EXTRACT, SAP2000_WORKER_ID,
};
use cemp_adapter_api::{OperationContext, OperationState, PermissionContext, PermissionScope};
use cemp_structural::Sap2000UnitPreset;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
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
    #[serde(default = "default_true")]
    pub dry_run: bool,
    #[serde(default)]
    pub allow_mock_host: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ResultsExtractParams {
    pub model_file: String,
    #[serde(default)]
    pub load_combos: Option<Vec<String>>,
    #[serde(default = "default_unit_preset")]
    pub unit_preset: Sap2000UnitPreset,
    #[serde(default)]
    pub allow_mock_host: bool,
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
    let (mut runtime, _) = acquire_sap2000_runtime(workspace, slot, allow_mock_host).await?;
    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: SAP2000_WORKER_ID.to_string(),
            operation_id: format!("op-sap2000-{}", uuid::Uuid::new_v4()),
            capability_id: capability_id.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: scope,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 60_000,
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
    let mut raw = run_sap2000_capability(
        workspace,
        slot,
        params.allow_mock_host,
        CAP_SAP2000_MODEL_INSPECT,
        PermissionScope::ReadOnly,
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

pub async fn handle_sap2000_analysis_preview_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000AnalysisPreviewParams,
) -> Result<Value, String> {
    run_sap2000_capability(
        workspace,
        slot,
        params.allow_mock_host,
        CAP_SAP2000_ANALYSIS_RUN,
        PermissionScope::MutationPreview,
        json!({
            "model_file": params.model_file,
            "load_cases": params.load_cases,
            "dry_run": params.dry_run,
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
    run_sap2000_capability(
        workspace,
        slot,
        params.allow_mock_host,
        CAP_SAP2000_RESULTS_EXTRACT,
        PermissionScope::ReadOnly,
        json!({
            "model_file": params.model_file,
            "load_combos": params.load_combos,
            "unit_preset": unit_str,
        }),
    )
    .await
}
