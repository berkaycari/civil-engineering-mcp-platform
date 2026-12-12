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

fn default_top_critical_count() -> usize {
    10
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
    #[serde(default = "default_true")]
    pub include_element_forces: bool,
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
    pub detail_level: cemp_structural::Sap2000ResultsDetailLevel,
    #[serde(default)]
    pub raw_output_path: Option<String>,
    #[serde(default = "default_top_critical_count")]
    pub top_critical_count: usize,
    #[serde(default)]
    pub tower_definitions: Vec<cemp_structural::Sap2000TowerEnvelopeSpec>,
    #[serde(default)]
    pub allow_mock_host: bool,
}

fn normalize_resolved_path(path: &Path) -> String {
    cemp_structural::normalize_sap2000_model_path(&path.to_string_lossy())
}

fn normalize_response_model_file(val: &mut Value) {
    if let Some(obj) = val.as_object_mut() {
        if let Some(mf) = obj
            .get("model_file")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
        {
            obj.insert(
                "model_file".to_string(),
                json!(cemp_structural::normalize_sap2000_model_path(&mf)),
            );
        }
    }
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
pub(crate) async fn run_sap2000_capability_ext(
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
        let prefix =
            if outcome.state == OperationState::Cancelled || outcome.cancellation_acknowledged {
                "CANCELLED"
            } else {
                "ERR_WORKER_FAILED"
            };
        let msg = outcome
            .error
            .map(|err| {
                if outcome.cancellation_acknowledged {
                    format!("CANCELLED ({}): {}", err.code, err.message)
                } else {
                    format!("{}: {}", err.code, err.message)
                }
            })
            .unwrap_or_else(|| {
                format!(
                    "{prefix}: SAP2000 worker operation ended in {:?}",
                    outcome.state
                )
            });
        return Err(msg);
    }

    let mut data = outcome
        .data
        .ok_or_else(|| "SAP2000 worker returned empty data.".to_string())?;
    if let Some(obj) = data.as_object_mut() {
        obj.insert(
            "worker_operation_id".to_string(),
            json!(outcome.operation_id),
        );
        if !outcome.warnings.is_empty() {
            obj.insert("worker_warnings".to_string(), json!(outcome.warnings));
        }
        if !outcome.progress_events.is_empty() {
            obj.insert(
                "progress_events".to_string(),
                json!(outcome.progress_events),
            );
        }
        if outcome.cancellation_acknowledged {
            obj.insert("cancellation_acknowledged".to_string(), json!(true));
        }
    }
    Ok(data)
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
        normalize_resolved_path(&safe)
    } else {
        cemp_structural::normalize_sap2000_model_path(&params.model_file)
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
    normalize_response_model_file(&mut raw);

    if params.include_model_data {
        if let Some(snapshot_val) = raw.get("model_snapshot").cloned().filter(|v| !v.is_null()) {
            let snapshot: cemp_structural::Sap2000RawModelSnapshot =
                serde_json::from_value(snapshot_val)
                    .map_err(|e| format!("Failed to deserialize SAP2000 model_snapshot: {e}"))?;
            let summary_joints = raw["joint_count"].as_u64().map(|v| v as usize);
            let summary_frames = raw["frame_count"].as_u64().map(|v| v as usize);
            let summary_areas = raw["area_count"].as_u64().map(|v| v as usize);
            let summary_links = raw
                .get("link_count")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let summary_restraints = raw
                .get("restraint_count")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let snap_restraints = snapshot
                .joints
                .iter()
                .filter(|j| j.restraint.iter().any(|&r| r))
                .count();
            if summary_joints != Some(snapshot.joints.len())
                || summary_frames != Some(snapshot.frames.len())
                || summary_areas != Some(snapshot.areas.len())
                || summary_links.is_some_and(|l| l != snapshot.links.len())
                || summary_restraints.is_some_and(|r| r != snap_restraints)
            {
                return Err(format!(
                    "SAP2000_INSPECT_COUNT_MISMATCH: summary ({:?}/{:?}/{:?}/{:?}/{:?}) disagrees with model_snapshot ({}/{}/{}/{}/{}).",
                    summary_joints,
                    summary_frames,
                    summary_areas,
                    summary_links,
                    summary_restraints,
                    snapshot.joints.len(),
                    snapshot.frames.len(),
                    snapshot.areas.len(),
                    snapshot.links.len(),
                    snap_restraints
                ));
            }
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
                obj.insert(
                    "unmatched_unused_defaults".to_string(),
                    serde_json::to_value(&mapped.unmatched_unused_defaults)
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
    cemp_project::manifest::compute_file_sha256(path)
        .map(|(digest, _)| digest)
        .map_err(|e| format!("Failed to read SAP2000 file '{}': {e}", path.display()))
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
        (normalize_resolved_path(&safe), Some(sha))
    } else {
        (
            cemp_structural::normalize_sap2000_model_path(&params.model_file),
            None,
        )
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

fn is_valid_sha256_hex(s: &str) -> bool {
    let trimmed = s.trim();
    trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit())
}

fn verify_requested_cases_finished(
    raw: &Value,
    requested_cases: Option<&[String]>,
) -> Result<Vec<String>, String> {
    let case_statuses = raw["case_statuses"].as_array().ok_or_else(|| {
        "SAP2000_SOLVE_UNVERIFIED: Missing case_statuses in solver response.".to_string()
    })?;
    let executed: Vec<String> = raw["cases_executed"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let expected: Vec<String> = if let Some(req) = requested_cases {
        let cleaned: Vec<String> = req
            .iter()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        if cleaned.is_empty() {
            executed.clone()
        } else {
            cleaned
        }
    } else {
        executed.clone()
    };
    if expected.is_empty() {
        return Err(
            "SAP2000_SOLVE_UNVERIFIED: No executed load cases reported by SAP2000 solver."
                .to_string(),
        );
    }
    for target in &expected {
        if let Some(req) = requested_cases {
            if !req.is_empty() && !executed.iter().any(|c| c == target) {
                return Err(format!(
                    "SAP2000_SOLVE_UNVERIFIED: Requested load case '{}' missing from cases_executed {:?}.",
                    target, executed
                ));
            }
        }
        let finished = case_statuses.iter().any(|st| {
            st["case_name"].as_str() == Some(target.as_str())
                && st["status_code"].as_i64() == Some(4)
        });
        if !finished {
            return Err(format!(
                "SAP2000_SOLVE_UNVERIFIED: Load case '{}' did not reach Finished (status_code == 4).",
                target
            ));
        }
    }
    Ok(expected)
}

fn resolve_workspace_project_revision(
    workspace: &Path,
    param_project_id: Option<&str>,
    param_project_revision: Option<u64>,
) -> Result<(Option<String>, Option<u64>), String> {
    let proj_path = workspace.join("cemp_project.json");
    if !proj_path.is_file() {
        return Ok((
            param_project_id.map(ToString::to_string),
            param_project_revision,
        ));
    }
    let project = cemp_project::Project::load_from_file(&proj_path)
        .map_err(|e| format!("Failed to load workspace cemp_project.json: {e}"))?;
    if let Some(pid) = param_project_id {
        if pid != project.id {
            return Err(format!(
                "PROJECT_MISMATCH: Requested project_id '{}' does not match workspace project '{}'.",
                pid, project.id
            ));
        }
    }
    if let Some(prev) = param_project_revision {
        if prev != project.revision {
            return Err(format!(
                "REVISION_MISMATCH: Requested project_revision {} does not match current workspace revision {}.",
                prev, project.revision
            ));
        }
    }
    Ok((Some(project.id), Some(project.revision)))
}

pub async fn handle_sap2000_reset_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    permission: &cemp_adapter_api::PermissionContext,
) -> Result<Value, String> {
    let report = slot
        .shutdown_authorized(permission, "explicit cemp_sap2000_reset")
        .await?;
    if !report.unresolved_operation_ids.is_empty() {
        Sap2000AnalysisLedger::record_worker_reset_unresolved(
            workspace,
            &report.unresolved_operation_ids,
        )?;
    }
    let unresolved_records = Sap2000AnalysisLedger::list_unresolved(workspace)?;
    let reset_ops = Sap2000AnalysisLedger::worker_reset_unresolved_operations(workspace)?;
    let unresolved_models: Vec<Value> = unresolved_records
        .iter()
        .map(|rec| {
            json!({
                "model_file": rec.model_file,
                "operation_id": rec.operation_id,
                "lifecycle_state": rec.lifecycle_state,
            })
        })
        .collect();
    let reconciliation_required = !unresolved_records.is_empty() || !reset_ops.is_empty();
    Ok(json!({
        "status": "reset",
        "worker": "sap2000",
        "had_active_runtime": report.had_active_runtime,
        "stopped_workers": report.stopped_workers,
        "permission_scope": "Destructive",
        "reconciliation_required": reconciliation_required,
        "unresolved_models": unresolved_models,
        "preserved_unresolved_operations": reset_ops,
        "message": if reconciliation_required {
            "cemp-sap2000-worker shut down and slot cleared; unresolved operation state preserved and requires cemp_sap2000_analysis_reconcile before further work on affected model(s)."
        } else {
            "cemp-sap2000-worker shut down and slot cleared; next SAP2000 call will spawn a fresh worker."
        }
    }))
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
        (normalize_resolved_path(&safe), Some(sha))
    } else {
        (
            cemp_structural::normalize_sap2000_model_path(&params.model_file),
            None,
        )
    };

    Sap2000AnalysisLedger::ensure_no_unresolved(workspace, &resolved_model_file)?;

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

    let status_str = raw["analysis_status"].as_str().unwrap_or("");
    let status_valid = if params.allow_mock_host {
        matches!(status_str, "completed" | "mock_completed")
    } else {
        status_str == "completed"
    };
    if !status_valid {
        let msg = format!(
            "SAP2000_SOLVE_UNVERIFIED: Expected completed analysis_status, got '{status_str}'."
        );
        let _ = Sap2000AnalysisLedger::mark_terminal(
            workspace,
            &resolved_model_file,
            &operation_id,
            SolverLifecycleState::ReconciliationRequired,
            true,
            None,
            &msg,
        );
        return Err(msg);
    }

    if let Err(msg) = verify_requested_cases_finished(&raw, params.load_cases.as_deref()) {
        let _ = Sap2000AnalysisLedger::mark_terminal(
            workspace,
            &resolved_model_file,
            &operation_id,
            SolverLifecycleState::ReconciliationRequired,
            true,
            None,
            &msg,
        );
        return Err(msg);
    }

    let is_locked = raw["is_locked"].as_bool().unwrap_or(false);
    if !is_locked {
        let msg = "SAP2000_MODEL_NOT_LOCKED_AFTER_SOLVE: Solver completed but model is not locked.";
        let _ = Sap2000AnalysisLedger::mark_terminal(
            workspace,
            &resolved_model_file,
            &operation_id,
            SolverLifecycleState::ReconciliationRequired,
            true,
            None,
            msg,
        );
        return Err(msg.to_string());
    }

    let worker_sha_after = raw["sdb_sha256_after"]
        .as_str()
        .map(str::trim)
        .filter(|s| is_valid_sha256_hex(s))
        .map(ToString::to_string);

    let sdb_sha_after = if !params.allow_mock_host {
        let disk_sha = match compute_file_sha256_hex(Path::new(&resolved_model_file)) {
            Ok(s) => s,
            Err(e) => {
                let msg = format!(
                    "SAP2000_SOLVE_UNVERIFIED: Solved .sdb file missing or unreadable on disk ({e})."
                );
                let _ = Sap2000AnalysisLedger::mark_terminal(
                    workspace,
                    &resolved_model_file,
                    &operation_id,
                    SolverLifecycleState::ReconciliationRequired,
                    true,
                    None,
                    &msg,
                );
                return Err(msg);
            }
        };
        let Some(reported) = worker_sha_after else {
            let msg = "SAP2000_SOLVE_UNVERIFIED: Missing or invalid post-solve sdb_sha256_after from SAP2000 worker.";
            let _ = Sap2000AnalysisLedger::mark_terminal(
                workspace,
                &resolved_model_file,
                &operation_id,
                SolverLifecycleState::ReconciliationRequired,
                true,
                None,
                msg,
            );
            return Err(msg.to_string());
        };
        if !reported.eq_ignore_ascii_case(&disk_sha) {
            let msg = format!(
                "SAP2000_SOLVE_UNVERIFIED: Post-solve .sdb SHA-256 mismatch (worker={}, disk={}).",
                reported, disk_sha
            );
            let _ = Sap2000AnalysisLedger::mark_terminal(
                workspace,
                &resolved_model_file,
                &operation_id,
                SolverLifecycleState::ReconciliationRequired,
                true,
                None,
                &msg,
            );
            return Err(msg);
        }
        disk_sha
    } else if let Ok(disk_sha) = compute_file_sha256_hex(Path::new(&resolved_model_file)) {
        if let Some(reported) = worker_sha_after {
            if !reported.eq_ignore_ascii_case(&disk_sha) {
                let msg = format!(
                    "SAP2000_SOLVE_UNVERIFIED: Mock .sdb SHA-256 mismatch (worker={}, disk={}).",
                    reported, disk_sha
                );
                let _ = Sap2000AnalysisLedger::mark_terminal(
                    workspace,
                    &resolved_model_file,
                    &operation_id,
                    SolverLifecycleState::ReconciliationRequired,
                    true,
                    None,
                    &msg,
                );
                return Err(msg);
            }
        }
        disk_sha
    } else if let Some(reported) = worker_sha_after {
        reported
    } else {
        let msg = "SAP2000_SOLVE_UNVERIFIED: Missing post-solve sdb_sha256_after.";
        let _ = Sap2000AnalysisLedger::mark_terminal(
            workspace,
            &resolved_model_file,
            &operation_id,
            SolverLifecycleState::ReconciliationRequired,
            true,
            None,
            msg,
        );
        return Err(msg.to_string());
    };

    Sap2000AnalysisLedger::mark_terminal(
        workspace,
        &resolved_model_file,
        &operation_id,
        SolverLifecycleState::Completed,
        false,
        Some(&sdb_sha_after),
        "SAP2000 analysis completed, requested cases finished, and saved .sdb verified.",
    )?;

    let evidence = SolverExecutionEvidence {
        solver_run_id: operation_id,
        application: "CSI SAP2000".to_string(),
        application_version: raw["program_version"].as_str().map(ToString::to_string),
        lifecycle_state: SolverLifecycleState::Completed,
        is_fake_solver: raw["is_mock_data"].as_bool().unwrap_or(true),
        has_results: is_locked,
        solved_model_sha256: sdb_sha_after.clone(),
        result_bundle_sha256: None,
        result_archive_path: None,
        manifest_integrity_valid: None,
        manifest_freshness_current: None,
        executed_at_utc: None,
    };

    normalize_response_model_file(&mut raw);
    let fallback_log = if raw.get("log_summary").is_none_or(|v| v.is_null()) {
        cemp_structural::parse_sap2000_solver_log_file(&resolved_model_file)
    } else {
        None
    };
    if let Some(obj) = raw.as_object_mut() {
        obj.insert("sdb_sha256_after".to_string(), json!(sdb_sha_after));
        obj.insert("post_solve_verified".to_string(), json!(true));
        obj.insert("analysis_plan_hash".to_string(), json!(plan_hash));
        obj.insert(
            "solver_execution_evidence".to_string(),
            serde_json::to_value(&evidence).map_err(|e| e.to_string())?,
        );
        if let Some(ref ls) = fallback_log {
            if let Some(ref lf) = ls.log_file {
                obj.entry("log_file".to_string())
                    .or_insert_with(|| json!(lf));
            }
            if let Some(ref lsha) = ls.log_sha256 {
                obj.entry("log_sha256".to_string())
                    .or_insert_with(|| json!(lsha));
            }
            obj.insert(
                "log_summary".to_string(),
                serde_json::to_value(ls).map_err(|e| e.to_string())?,
            );
        }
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
        normalize_resolved_path(&safe)
    } else {
        cemp_structural::normalize_sap2000_model_path(&params.model_file)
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
    normalize_response_model_file(&mut raw);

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
        normalize_resolved_path(&safe)
    } else {
        cemp_structural::normalize_sap2000_model_path(&params.model_file)
    };

    let mut preview_raw = run_sap2000_capability_ext(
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
    .await?;
    normalize_response_model_file(&mut preview_raw);
    if !params.allow_mock_host {
        if let Some(plan) = case_read_plan(&preview_raw) {
            preview_raw["case_read_plan"] = plan;
        }
    }
    Ok(preview_raw)
}

// Each batch is a separate read. Do not replay an operation or include output paths.
fn case_read_plan(preview: &Value) -> Option<Value> {
    let sha = preview["sdb_sha256"].as_str()?;
    if preview["is_locked"] != true || !is_valid_sha256_hex(sha) || preview["is_mock_data"] == true
    {
        return None;
    }
    let selected = preview["selected_cases"].as_array()?;
    let finished = preview["available_finished_cases"].as_array()?;
    if selected.is_empty() || selected.len() > 4096 {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut batches = Vec::new();
    for case in selected {
        let name = case.as_str()?;
        if name.trim().is_empty() || !finished.contains(case) || !seen.insert(name) {
            return None;
        }
        batches.push(json!({"load_cases":[name],"expected_sdb_sha256":sha}));
    }
    Some(json!({"scope":"individual_load_cases_only","batches":batches}))
}

#[test]
fn result_batches_require_finished_cases_and_locked_identity() {
    let names: Vec<_> = (0..17).map(|n| format!("case-{n}")).collect();
    let mut p = json!({"is_locked":true,"sdb_sha256":"a".repeat(64),"selected_cases":names,"available_finished_cases":names});
    let plan = case_read_plan(&p).unwrap();
    let batches = plan["batches"].as_array().unwrap();
    assert_eq!(batches.len(), 17);
    for (batch, name) in batches.iter().zip(&names) {
        assert_eq!(batch["load_cases"], json!([name]));
        assert_eq!(batch["expected_sdb_sha256"], p["sdb_sha256"]);
    }
    p["is_locked"] = json!(false);
    assert!(case_read_plan(&p).is_none());
    p["is_locked"] = json!(true);
    p["available_finished_cases"] = json!([]);
    assert!(case_read_plan(&p).is_none());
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
        normalize_resolved_path(&safe)
    } else {
        cemp_structural::normalize_sap2000_model_path(&params.model_file)
    };

    let resolved_raw_output_path = match &params.raw_output_path {
        Some(rel) => {
            let safe = cemp_project::manifest::resolve_safe_workspace_path(workspace, rel)
                .map_err(|e| format!("Invalid raw_output_path '{rel}': {e}"))?;
            Some(normalize_resolved_path(&safe))
        }
        None => None,
    };

    Sap2000AnalysisLedger::ensure_no_unresolved(workspace, &resolved_model_file)?;

    let (bound_project_id, bound_project_revision) = resolve_workspace_project_revision(
        workspace,
        params.project_id.as_deref(),
        params.project_revision,
    )?;

    let ledger_record = Sap2000AnalysisLedger::get_record(workspace, &resolved_model_file)?;
    let ledger_verified_sha = ledger_record
        .as_ref()
        .filter(|r| {
            !r.unresolved && r.lifecycle_state == cemp_structural::SolverLifecycleState::Completed
        })
        .and_then(|r| r.sdb_sha256_after.clone());

    if let (Some(req_sha), Some(led_sha)) = (&params.expected_sdb_sha256, &ledger_verified_sha) {
        if !req_sha.trim().eq_ignore_ascii_case(led_sha.trim()) {
            return Err(format!(
                "SAP2000_SDB_HASH_MISMATCH: expected_sdb_sha256 '{}' does not match verified ledger solved hash '{}'.",
                req_sha, led_sha
            ));
        }
    }

    let disk_sdb_sha_before = if !params.allow_mock_host
        && Path::new(&resolved_model_file).is_file()
    {
        let sha = compute_file_sha256_hex(Path::new(&resolved_model_file))?;
        if let Some(ref led_sha) = ledger_verified_sha {
            if !sha.eq_ignore_ascii_case(led_sha.trim()) {
                return Err(format!(
                    "SAP2000_SDB_HASH_MISMATCH: Disk .sdb SHA-256 '{}' does not match verified ledger solved hash '{}'.",
                    sha, led_sha
                ));
            }
        }
        Some(sha)
    } else {
        None
    };

    if let (Some(expected), Some(actual)) = (&params.expected_sdb_sha256, &disk_sdb_sha_before) {
        if !expected.trim().eq_ignore_ascii_case(actual) {
            return Err("SAP2000_SDB_HASH_MISMATCH: model changed since results preview. Reconcile before reading.".into());
        }
    }

    let expected_sha = params
        .expected_sdb_sha256
        .clone()
        .or_else(|| ledger_verified_sha.clone())
        .or_else(|| disk_sdb_sha_before.clone());

    let detail_str = match params.detail_level {
        cemp_structural::Sap2000ResultsDetailLevel::Summary => "summary",
        cemp_structural::Sap2000ResultsDetailLevel::Envelope => "envelope",
        cemp_structural::Sap2000ResultsDetailLevel::Full => "full",
    };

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
            "include_element_forces": params.include_element_forces,
            "expected_sdb_sha256": expected_sha,
            "target_group": params.target_group,
            "detail_level": detail_str,
            "raw_output_path": resolved_raw_output_path,
            "top_critical_count": params.top_critical_count,
            "tower_definitions": params.tower_definitions,
            "dry_run": false,
        }),
    )
    .await?;
    normalize_response_model_file(&mut raw);

    let expected_eunits = params.unit_preset.sap2000_eunits_code();
    let returned_eunits = raw["present_eunits_code"]
        .as_i64()
        .map(|v| v as i32)
        .ok_or_else(|| "SAP2000_UNIT_UNVERIFIED: Missing present_eunits_code.".to_string())?;
    if returned_eunits != expected_eunits {
        return Err(format!(
            "SAP2000_UNIT_MISMATCH: Expected eUnits code {} for {:?}, got {}.",
            expected_eunits, params.unit_preset, returned_eunits
        ));
    }

    let disk_sdb_sha = if !params.allow_mock_host {
        Some(compute_file_sha256_hex(Path::new(&resolved_model_file))?)
    } else {
        None
    };

    if let Some(ref d_sha) = disk_sdb_sha {
        let worker_sha = raw["sdb_sha256"].as_str().map(str::trim).ok_or_else(|| {
            "SAP2000_SDB_UNVERIFIED: Missing sdb_sha256 from extraction worker.".to_string()
        })?;
        if !worker_sha.eq_ignore_ascii_case(d_sha) {
            return Err(format!(
                "SAP2000_SDB_HASH_MISMATCH: Worker reported sdb_sha256 '{}', actual disk SHA-256 is '{}'.",
                worker_sha, d_sha
            ));
        }
    }

    let selected_cases: Vec<String> = raw["selected_cases"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let selected_combos: Vec<String> = raw["selected_combos"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    if let Some(req_cases) = params.load_cases.as_ref() {
        for c in req_cases {
            if !selected_cases.iter().any(|sc| sc == c.trim()) {
                return Err(format!(
                    "SAP2000_CASE_BINDING_MISMATCH: Requested load case '{}' missing from selected_cases {:?}.",
                    c, selected_cases
                ));
            }
        }
    }
    if let Some(req_combos) = params.load_combos.as_ref() {
        for cb in req_combos {
            if !selected_combos.iter().any(|sc| sc == cb.trim()) {
                return Err(format!(
                    "SAP2000_COMBO_BINDING_MISMATCH: Requested load combo '{}' missing from selected_combos {:?}.",
                    cb, selected_combos
                ));
            }
        }
    }

    let offloaded_to_disk = raw.get("raw_output_file").is_some_and(|v| !v.is_null());
    let has_inline_raw_rows = raw.get("joint_displ_rows").is_some_and(|v| v.is_array());
    let model_sha = disk_sdb_sha
        .clone()
        .or_else(|| raw["sdb_sha256"].as_str().map(ToString::to_string));

    let opt_array = |field: &str| -> Value {
        raw.get(field)
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or_else(|| json!([]))
    };

    if has_inline_raw_rows
        && params.detail_level == cemp_structural::Sap2000ResultsDetailLevel::Full
        && !offloaded_to_disk
    {
        let raw_snapshot = cemp_structural::Sap2000RawResultsSnapshot {
            model_file: raw["model_file"]
                .as_str()
                .map(cemp_structural::normalize_sap2000_model_path)
                .unwrap_or_else(|| resolved_model_file.clone()),
            present_eunits_code: returned_eunits,
            program_version: raw["program_version"].as_str().map(ToString::to_string),
            oapi_version: raw["oapi_version"].as_f64(),
            joint_displ_rows: serde_json::from_value(opt_array("joint_displ_rows"))
                .map_err(|e| format!("Invalid joint_displ_rows: {e}"))?,
            joint_react_rows: serde_json::from_value(opt_array("joint_react_rows"))
                .map_err(|e| format!("Invalid joint_react_rows: {e}"))?,
            base_react_rows: serde_json::from_value(opt_array("base_react_rows"))
                .map_err(|e| format!("Invalid base_react_rows: {e}"))?,
            frame_force_rows: if params.include_element_forces {
                serde_json::from_value(opt_array("frame_force_rows"))
                    .map_err(|e| format!("Invalid frame_force_rows: {e}"))?
            } else {
                Vec::new()
            },
            area_force_rows: if params.include_element_forces {
                serde_json::from_value(opt_array("area_force_rows"))
                    .map_err(|e| format!("Invalid area_force_rows: {e}"))?
            } else {
                Vec::new()
            },
            link_force_rows: if params.include_element_forces {
                serde_json::from_value(opt_array("link_force_rows"))
                    .map_err(|e| format!("Invalid link_force_rows: {e}"))?
            } else {
                Vec::new()
            },
            modal_period_rows: serde_json::from_value(opt_array("modal_period_rows"))
                .map_err(|e| format!("Invalid modal_period_rows: {e}"))?,
            mode_shape_rows: serde_json::from_value(opt_array("mode_shape_rows"))
                .map_err(|e| format!("Invalid mode_shape_rows: {e}"))?,
            joint_acc_abs_rows: serde_json::from_value(opt_array("joint_acc_abs_rows"))
                .map_err(|e| format!("Invalid joint_acc_abs_rows: {e}"))?,
        };

        let mapped = cemp_structural::map_sap2000_results_to_bundles_with_options(
            &raw_snapshot,
            params.name_map.as_ref(),
            bound_project_id.clone(),
            bound_project_revision,
            model_sha.clone(),
            params.include_element_forces,
        )?;

        let mut effective_bundle_sha = mapped.result_bundle_sha256.clone();
        let mut persisted_bundle_path: Option<String> = None;
        if let Some(ref out_rel) = params.output_bundle_path {
            let out_path = cemp_project::manifest::resolve_safe_workspace_path(workspace, out_rel)
                .map_err(|e| format!("Invalid output_bundle_path '{}': {e}", out_rel))?;
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let bytes =
                serde_json::to_vec_pretty(&mapped.result_bundle).map_err(|e| e.to_string())?;
            cemp_project::write_file_atomically(&out_path, &bytes)
                .map_err(|e| format!("Failed to persist SAP2000 result bundle: {e}"))?;
            let persisted: cemp_structural::StructuralResultBundle =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            effective_bundle_sha = persisted
                .canonical_sha256()
                .map_err(|e| format!("Failed to compute persisted bundle SHA-256: {e}"))?;
            persisted_bundle_path = Some(normalize_resolved_path(&out_path));
        }

        let summary_missing = raw.get("analysis_summary").is_none_or(|v| v.is_null());
        let rust_summary = if summary_missing {
            Some(cemp_structural::build_sap2000_compact_analysis_summary(
                &raw_snapshot,
                &cemp_structural::Sap2000SummaryInputContext {
                    sdb_sha256: model_sha.clone(),
                    detail_level: params.detail_level,
                    include_element_forces: params.include_element_forces,
                    log_summary: cemp_structural::parse_sap2000_solver_log_file(
                        &resolved_model_file,
                    ),
                    top_critical_count: params.top_critical_count,
                    ..Default::default()
                },
            )?)
        } else {
            None
        };

        if let Some(obj) = raw.as_object_mut() {
            obj.insert(
                "result_bundle".to_string(),
                serde_json::to_value(&mapped.result_bundle).map_err(|e| e.to_string())?,
            );
            obj.insert(
                "result_bundle_sha256".to_string(),
                json!(effective_bundle_sha),
            );
            if let Some(path) = persisted_bundle_path {
                obj.insert("result_bundle_path".to_string(), json!(path));
            }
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
            if let Some(ref rs) = rust_summary {
                obj.insert(
                    "analysis_summary".to_string(),
                    serde_json::to_value(rs).map_err(|e| e.to_string())?,
                );
            }
        }
    } else if let Some(ref out_rel) = params.output_bundle_path {
        // Persist full StructuralResultBundle to disk from raw_output_file if requested
        if let Some(raw_path_str) = raw
            .get("raw_output_file")
            .and_then(|v| v.get("path"))
            .and_then(|v| v.as_str())
        {
            if let Ok(disk_bytes) = std::fs::read(raw_path_str) {
                if let Ok(raw_snapshot) = serde_json::from_slice::<
                    cemp_structural::Sap2000RawResultsSnapshot,
                >(&disk_bytes)
                {
                    let disk_json: Option<Value> = serde_json::from_slice(&disk_bytes).ok();
                    let effective_inc_forces = disk_json
                        .as_ref()
                        .and_then(|v| v.get("include_element_forces"))
                        .and_then(|v| v.as_bool())
                        .unwrap_or(params.include_element_forces);
                    let mapped = cemp_structural::map_sap2000_results_to_bundles_with_options(
                        &raw_snapshot,
                        params.name_map.as_ref(),
                        bound_project_id.clone(),
                        bound_project_revision,
                        model_sha.clone(),
                        effective_inc_forces,
                    )?;
                    let out_path =
                        cemp_project::manifest::resolve_safe_workspace_path(workspace, out_rel)
                            .map_err(|e| {
                                format!("Invalid output_bundle_path '{}': {e}", out_rel)
                            })?;
                    if let Some(parent) = out_path.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    let bytes = serde_json::to_vec_pretty(&mapped.result_bundle)
                        .map_err(|e| e.to_string())?;
                    cemp_project::write_file_atomically(&out_path, &bytes)
                        .map_err(|e| format!("Failed to persist SAP2000 result bundle: {e}"))?;
                    let bundle_sha = format!("{:x}", Sha256::digest(&bytes));
                    if let Some(obj) = raw.as_object_mut() {
                        obj.insert(
                            "result_bundle_path".to_string(),
                            json!(normalize_resolved_path(&out_path)),
                        );
                        obj.insert("result_bundle_sha256".to_string(), json!(bundle_sha));
                    }
                }
            }
        }
    }

    if let Some(obj) = raw.as_object_mut() {
        obj.insert(
            "element_forces_included".to_string(),
            json!(params.include_element_forces),
        );
        if !params.include_element_forces && obj.get("omitted_sections").is_none_or(|v| v.is_null())
        {
            obj.insert(
                "omitted_sections".to_string(),
                json!([
                    "frame_forces",
                    "area_forces",
                    "link_forces",
                    "critical_element_envelopes"
                ]),
            );
        }
        obj.insert(
            "extraction_binding".to_string(),
            json!({
                "model_file": resolved_model_file,
                "sdb_sha256": model_sha,
                "requested_cases": params.load_cases,
                "selected_cases": selected_cases,
                "requested_combos": params.load_combos,
                "selected_combos": selected_combos,
                "unit_preset": unit_str,
                "present_eunits_code": returned_eunits,
                "project_id": bound_project_id,
                "project_revision": bound_project_revision,
                "element_forces_included": params.include_element_forces,
                "verified_against_ledger": ledger_verified_sha.is_some(),
            }),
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

const SAP2000_MODEL_TOKEN_DOMAIN: &str = "cemp.sap2000.model.apply.v1";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ModelPreviewParams {
    pub model_file: String,
    #[serde(default)]
    pub extended_model_path: Option<String>,
    #[serde(default)]
    pub extended_model_json: Option<Value>,
    #[serde(default)]
    pub groups: Option<Vec<cemp_structural::Sap2000BuildGroupAssign>>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub allow_mock_host: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ModelApplyParams {
    pub model_file: String,
    #[serde(default)]
    pub extended_model_path: Option<String>,
    #[serde(default)]
    pub extended_model_json: Option<Value>,
    #[serde(default)]
    pub groups: Option<Vec<cemp_structural::Sap2000BuildGroupAssign>>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub allow_mock_host: bool,
    #[serde(default)]
    pub approved: bool,
    pub approval_token: String,
    #[serde(default = "default_true")]
    pub verify_readback: bool,
    #[serde(default)]
    pub readback_tolerance_m: Option<f64>,
}

struct PreparedSap2000ModelPlan {
    target_path: std::path::PathBuf,
    resolved_model_file: String,
    target_exists: bool,
    spec: cemp_structural::Sap2000ModelBuildSpec,
    plan_hash: String,
}

fn load_and_build_sap2000_model_plan(
    workspace: &Path,
    model_file: &str,
    extended_model_path: Option<&str>,
    extended_model_json: Option<&Value>,
    groups: Option<&[cemp_structural::Sap2000BuildGroupAssign]>,
    overwrite: bool,
) -> Result<PreparedSap2000ModelPlan, String> {
    let trimmed = model_file.trim();
    if trimmed.is_empty() || !trimmed.to_ascii_lowercase().ends_with(".sdb") {
        return Err(format!(
            "Invalid SAP2000 model_file '{model_file}': target must be a workspace-relative '.sdb' file."
        ));
    }

    let safe_target = cemp_project::manifest::resolve_safe_workspace_path(workspace, trimmed)
        .map_err(|e| format!("Invalid SAP2000 model_file '{model_file}': {e}"))?;
    let resolved_model_file = normalize_resolved_path(&safe_target);

    let ext: cemp_structural::ExtendedStructuralModel =
        match (extended_model_path, extended_model_json) {
            (Some(rel_path), None) => {
                let safe_src =
                    cemp_project::manifest::resolve_safe_workspace_path(workspace, rel_path)
                        .map_err(|e| format!("Invalid extended_model_path '{rel_path}': {e}"))?;
                let bytes = std::fs::read(&safe_src).map_err(|e| {
                    format!(
                        "Failed to read extended_model_path '{}': {e}",
                        safe_src.display()
                    )
                })?;
                serde_json::from_slice(&bytes).map_err(|e| {
                    format!(
                        "Failed to parse ExtendedStructuralModel from '{}': {e}",
                        safe_src.display()
                    )
                })?
            }
            (None, Some(inline_val)) => serde_json::from_value(inline_val.clone())
                .map_err(|e| format!("Failed to parse inline extended_model_json: {e}"))?,
            _ => {
                return Err(
                    "Provide exactly one of `extended_model_path` or `extended_model_json`."
                        .to_string(),
                );
            }
        };

    ext.validate()
        .map_err(|e| format!("ExtendedStructuralModel validation failed: {e}"))?;

    let spec = cemp_structural::build_sap2000_model_build_spec(
        &ext,
        groups.map(|g| g.to_vec()).unwrap_or_default(),
    )?;

    if !spec.merge_tol_m.is_finite() || spec.merge_tol_m <= 0.0 || spec.merge_tol_m > 1.0e-4 {
        return Err(format!(
            "BLOCKED (merge_tol_safety): merge_tol_m ({}) must be finite in (0, 1e-4] m.",
            spec.merge_tol_m
        ));
    }

    let target_exists = safe_target.exists();
    if target_exists && !safe_target.is_file() {
        return Err(format!(
            "Invalid SAP2000 model_file '{model_file}': target exists and is not a regular file."
        ));
    }
    let existing_sha256 = if target_exists {
        Some(compute_file_sha256_hex(&safe_target)?)
    } else {
        None
    };

    let canonical_spec = serde_json::to_string(&spec).map_err(|e| e.to_string())?;
    let plan_input = serde_json::json!({
        "model_file": resolved_model_file,
        "overwrite": overwrite,
        "existing_sha256": existing_sha256,
        "spec": canonical_spec,
    })
    .to_string();
    let plan_hash = format!("{:x}", Sha256::digest(plan_input.as_bytes()));

    Ok(PreparedSap2000ModelPlan {
        target_path: safe_target,
        resolved_model_file,
        target_exists,
        spec,
        plan_hash,
    })
}

pub async fn handle_sap2000_model_preview_with_slot(
    workspace: &Path,
    _slot: &PersistentWorkerSlot,
    params: &Sap2000ModelPreviewParams,
) -> Result<Value, String> {
    // Avoid loading a potentially large model when a signed preview cannot be issued.
    cemp_project::security::get_approval_signing_key()?;
    let plan = load_and_build_sap2000_model_plan(
        workspace,
        &params.model_file,
        params.extended_model_path.as_deref(),
        params.extended_model_json.as_ref(),
        params.groups.as_deref(),
        params.overwrite,
    )?;

    if plan.target_exists && !params.overwrite {
        return Err(format!(
            "BLOCKED (target_exists): SAP2000 target '{}' already exists and overwrite=false.",
            params.model_file
        ));
    }

    let approval_token =
        SignedApprovalToken::issue(SAP2000_MODEL_TOKEN_DOMAIN, &plan.plan_hash, None, None, 900)?;

    Ok(json!({
        "status": "PREVIEW_READY",
        "model_file": plan.resolved_model_file,
        "plan_hash": plan.plan_hash,
        "approval_token": approval_token,
        "approval_required": true,
        "merge_tol_m": plan.spec.merge_tol_m,
        "target_exists": plan.target_exists,
        "backup_required": plan.target_exists,
        "filtered_non_structural_contours": plan.spec.filtered_non_structural_contours,
        "summary": {
            "materials": plan.spec.materials.len(),
            "frame_sections": plan.spec.frame_sections.len(),
            "area_sections": plan.spec.area_sections.len(),
            "link_properties": plan.spec.link_properties.len(),
            "diaphragm_groups": plan.spec.diaphragm_groups.len(),
            "joints": plan.spec.joints.len(),
            "frames": plan.spec.frames.len(),
            "areas": plan.spec.areas.len(),
            "links": plan.spec.links.len(),
            "groups": plan.spec.groups.len(),
            "load_patterns": plan.spec.load_patterns.len(),
            "nodal_forces": plan.spec.nodal_forces.len(),
            "modal_cases": plan.spec.modal_cases.len(),
            "th_functions": plan.spec.th_functions.len(),
            "th_cases": plan.spec.th_cases.len(),
            "rs_functions": plan.spec.rs_functions.len(),
            "rs_cases": plan.spec.rs_cases.len(),
            "load_combos": plan.spec.load_combos.len(),
            "filtered_non_structural_contours": plan.spec.filtered_non_structural_contours.len(),
        },
        "verification_level": "ContractVerified",
    }))
}

fn restore_or_cleanup_target_sdb(
    target_path: &Path,
    backup_path: Option<&Path>,
    target_existed_before: bool,
) {
    if let Some(bak) = backup_path {
        if bak.exists() {
            let _ = std::fs::copy(bak, target_path);
            let _ = std::fs::remove_file(bak);
        }
    } else if !target_existed_before && target_path.exists() {
        let _ = std::fs::remove_file(target_path);
    }
}

fn approx_eq_rel_or_abs(actual: f64, expected: f64, rel_tol: f64, abs_tol: f64) -> bool {
    if !actual.is_finite() || !expected.is_finite() {
        return false;
    }
    let scale = expected.abs().max(actual.abs());
    (actual - expected).abs() <= abs_tol.max(rel_tol * scale)
}

/// Verifies a readback [`Sap2000RawModelSnapshot`] against the requested build `spec`,
/// validating counts, joint coordinates, restraints, nodal masses, frame endpoints & sections,
/// area vertices & sections, and isotropic/orthotropic material constants in SI units.
pub fn verify_sap2000_model_readback_against_spec(
    snapshot: &cemp_structural::Sap2000RawModelSnapshot,
    spec: &cemp_structural::Sap2000ModelBuildSpec,
    tol_m: f64,
) -> Result<(String, f64), String> {
    if snapshot.joints.len() != spec.joints.len() {
        return Err(format!(
            "joint count mismatch (expected {}, readback {})",
            spec.joints.len(),
            snapshot.joints.len()
        ));
    }
    if snapshot.frames.len() != spec.frames.len() {
        return Err(format!(
            "frame count mismatch (expected {}, readback {})",
            spec.frames.len(),
            snapshot.frames.len()
        ));
    }
    if snapshot.areas.len() != spec.areas.len() {
        return Err(format!(
            "area count mismatch (expected {}, readback {})",
            spec.areas.len(),
            snapshot.areas.len()
        ));
    }

    let f =
        cemp_structural::Sap2000UnitPreset::from_sap2000_eunits_code(snapshot.present_eunits_code)
            .ok_or_else(|| {
                format!(
                    "unsupported SAP2000 readback unit code {}",
                    snapshot.present_eunits_code
                )
            })?
            .si_factors();

    let read_joints: std::collections::BTreeMap<&str, &cemp_structural::Sap2000RawJoint> = snapshot
        .joints
        .iter()
        .map(|j| (j.name.as_str(), j))
        .collect();
    let mut max_coord_error_m = 0.0_f64;
    for expected in &spec.joints {
        let actual = read_joints
            .get(expected.name.as_str())
            .ok_or_else(|| format!("missing readback joint '{}'", expected.name))?;
        let dx = actual.x * f.length_to_m - expected.x;
        let dy = actual.y * f.length_to_m - expected.y;
        let dz = actual.z * f.length_to_m - expected.z;
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if !dist.is_finite() || dist > tol_m {
            return Err(format!(
                "joint '{}' coordinate drift {:.3e} m exceeds tolerance {:.3e} m",
                expected.name, dist, tol_m
            ));
        }
        if actual.restraint != expected.restraint {
            return Err(format!(
                "joint '{}' restraint mismatch (expected {:?}, readback {:?})",
                expected.name, expected.restraint, actual.restraint
            ));
        }
        for (axis_idx, &exp_m) in expected.mass[0..3].iter().enumerate() {
            let act_m = actual.mass[axis_idx] * f.mass_to_kg;
            if !approx_eq_rel_or_abs(act_m, exp_m, 1.0e-3, 1.0e-9) {
                return Err(format!(
                    "joint '{}' translational mass[{}] mismatch (expected {:.6e} kg, readback {:.6e} kg)",
                    expected.name, axis_idx, exp_m, act_m
                ));
            }
        }
        max_coord_error_m = max_coord_error_m.max(dist);
    }

    let read_frames: std::collections::BTreeMap<&str, &cemp_structural::Sap2000RawFrame> = snapshot
        .frames
        .iter()
        .map(|fr| (fr.name.as_str(), fr))
        .collect();
    for expected in &spec.frames {
        let actual = read_frames
            .get(expected.name.as_str())
            .ok_or_else(|| format!("missing readback frame '{}'", expected.name))?;
        if actual.point1 != expected.point1 || actual.point2 != expected.point2 {
            return Err(format!(
                "frame '{}' connectivity mismatch (expected ({}, {}), readback ({}, {}))",
                expected.name, expected.point1, expected.point2, actual.point1, actual.point2
            ));
        }
        if actual.section_name != expected.section_name {
            return Err(format!(
                "frame '{}' section mismatch (expected '{}', readback '{}')",
                expected.name, expected.section_name, actual.section_name
            ));
        }
        if actual.release_i != expected.release_i || actual.release_j != expected.release_j {
            return Err(format!(
                "frame '{}' end releases differ from the build spec",
                expected.name
            ));
        }
        for dof in 0..6 {
            let k_scale = if dof < 3 {
                f.trans_stiffness_to_nm
            } else {
                f.rot_stiffness_to_nm_rad
            };
            let act_i = actual.release_start_stiffness[dof] * k_scale;
            if !approx_eq_rel_or_abs(act_i, expected.release_start_stiffness[dof], 1.0e-3, 1.0e-6) {
                return Err(format!(
                    "frame '{}' start partial-fixity stiffness[{}] mismatch (expected {:.4e}, readback {:.4e})",
                    expected.name, dof, expected.release_start_stiffness[dof], act_i
                ));
            }
            let act_j = actual.release_end_stiffness[dof] * k_scale;
            if !approx_eq_rel_or_abs(act_j, expected.release_end_stiffness[dof], 1.0e-3, 1.0e-6) {
                return Err(format!(
                    "frame '{}' end partial-fixity stiffness[{}] mismatch (expected {:.4e}, readback {:.4e})",
                    expected.name, dof, expected.release_end_stiffness[dof], act_j
                ));
            }
        }
    }

    if !spec.links.is_empty() {
        let read_links: std::collections::BTreeMap<&str, &cemp_structural::Sap2000RawLink> =
            snapshot
                .links
                .iter()
                .map(|l| (l.name.as_str(), l))
                .collect();
        for expected in &spec.links {
            let actual = read_links
                .get(expected.name.as_str())
                .ok_or_else(|| format!("missing readback link '{}'", expected.name))?;
            if actual.point1 != expected.point1
                || actual.point2 != expected.point2
                || actual.property_name != expected.property_name
            {
                return Err(format!(
                    "link '{}' mismatch (expected ({}, {}, {}), readback ({}, {}, {}))",
                    expected.name,
                    expected.point1,
                    expected.point2,
                    expected.property_name,
                    actual.point1,
                    actual.point2,
                    actual.property_name
                ));
            }
        }
    }

    if !spec.diaphragm_groups.is_empty() {
        let read_diaph: std::collections::BTreeMap<&str, &cemp_structural::Sap2000DiaphragmGroup> =
            snapshot
                .diaphragm_groups
                .iter()
                .map(|d| (d.name.as_str(), d))
                .collect();
        for expected in &spec.diaphragm_groups {
            let actual = read_diaph
                .get(expected.name.as_str())
                .ok_or_else(|| format!("missing readback diaphragm group '{}'", expected.name))?;
            let exp_set: std::collections::BTreeSet<&str> =
                expected.joint_names.iter().map(String::as_str).collect();
            let act_set: std::collections::BTreeSet<&str> =
                actual.joint_names.iter().map(String::as_str).collect();
            if exp_set != act_set {
                return Err(format!(
                    "diaphragm group '{}' joint set mismatch (expected {}, readback {})",
                    expected.name,
                    exp_set.len(),
                    act_set.len()
                ));
            }
        }
    }

    if !spec.th_cases.is_empty() && !snapshot.th_case_details.is_empty() {
        let read_th: std::collections::BTreeMap<&str, &cemp_structural::Sap2000RawThCaseDetail> =
            snapshot
                .th_case_details
                .iter()
                .map(|t| (t.name.as_str(), t))
                .collect();
        for expected in &spec.th_cases {
            let actual = read_th
                .get(expected.name.as_str())
                .ok_or_else(|| format!("missing readback TH case '{}'", expected.name))?;
            if actual.th_func_name != expected.th_func_name
                || actual.direction_dof != expected.direction_dof
                || !approx_eq_rel_or_abs(actual.scale_factor, expected.scale_factor, 1.0e-3, 1.0e-6)
            {
                return Err(format!(
                    "TH case '{}' mismatch (expected fn={},dir={},sf={:.4e}; readback fn={},dir={},sf={:.4e})",
                    expected.name,
                    expected.th_func_name,
                    expected.direction_dof,
                    expected.scale_factor,
                    actual.th_func_name,
                    actual.direction_dof,
                    actual.scale_factor
                ));
            }
        }
    }

    let read_areas: std::collections::BTreeMap<&str, &cemp_structural::Sap2000RawArea> = snapshot
        .areas
        .iter()
        .map(|a| (a.name.as_str(), a))
        .collect();
    for expected in &spec.areas {
        let actual = read_areas
            .get(expected.name.as_str())
            .ok_or_else(|| format!("missing readback area '{}'", expected.name))?;
        if actual.point_names.len() != expected.point_names.len() {
            return Err(format!(
                "area '{}' vertex count mismatch (expected {}, readback {})",
                expected.name,
                expected.point_names.len(),
                actual.point_names.len()
            ));
        }
        let exp_set: std::collections::BTreeSet<&str> =
            expected.point_names.iter().map(String::as_str).collect();
        let act_set: std::collections::BTreeSet<&str> =
            actual.point_names.iter().map(String::as_str).collect();
        if act_set != exp_set {
            return Err(format!(
                "area '{}' connectivity mismatch (expected {:?}, readback {:?})",
                expected.name, expected.point_names, actual.point_names
            ));
        }
        let matches_winding = (0..actual.point_names.len()).any(|start| {
            expected
                .point_names
                .iter()
                .enumerate()
                .all(|(index, expected)| {
                    actual.point_names[(start + index) % actual.point_names.len()] == *expected
                })
        });
        if !matches_winding {
            return Err(format!(
                "area '{}' vertex order changes its orientation",
                expected.name
            ));
        }
        let axis_delta = (actual.local_axis_angle_deg - expected.local_axis_angle_deg + 180.0)
            .rem_euclid(360.0)
            - 180.0;
        if !axis_delta.is_finite()
            || axis_delta.abs() > 1.0e-5
            || actual.local_axes_advanced != expected.local_axes_advanced
        {
            return Err(format!(
                "area '{}' local axis mismatch (expected {}, readback {})",
                expected.name, expected.local_axis_angle_deg, actual.local_axis_angle_deg
            ));
        }
        if actual.property_name != expected.property_name {
            return Err(format!(
                "area '{}' section mismatch (expected '{}', readback '{}')",
                expected.name, expected.property_name, actual.property_name
            ));
        }
    }

    if !spec.frame_sections.is_empty() {
        let read_secs: std::collections::BTreeMap<&str, &cemp_structural::Sap2000RawFrameSection> =
            snapshot
                .frame_sections
                .iter()
                .map(|fs| (fs.name.as_str(), fs))
                .collect();
        for expected in &spec.frame_sections {
            let actual = read_secs
                .get(expected.name.as_str())
                .ok_or_else(|| format!("missing readback frame section '{}'", expected.name))?;
            let exp_is_rect = {
                let low = expected.prop_type.trim().to_ascii_lowercase();
                (low == "rectangular"
                    || low == "rectangle"
                    || low.starts_with("rectangle:")
                    || low.starts_with("rectangular:"))
                    && expected.depth_m.is_some_and(|v| v.is_finite() && v > 0.0)
                    && expected.breadth_m.is_some_and(|v| v.is_finite() && v > 0.0)
            };
            if exp_is_rect {
                if !actual.prop_type.eq_ignore_ascii_case("Rectangular") {
                    return Err(format!(
                        "frame section '{}' prop_type mismatch (expected Rectangular, readback '{}')",
                        expected.name, actual.prop_type
                    ));
                }
                let exp_d = expected.depth_m.unwrap();
                let exp_b = expected.breadth_m.unwrap();
                let act_d = actual.depth_m.ok_or_else(|| {
                    format!(
                        "readback Rectangular frame section '{}' missing depth_m (T3)",
                        expected.name
                    )
                })? * f.length_to_m;
                let act_b = actual.breadth_m.ok_or_else(|| {
                    format!(
                        "readback Rectangular frame section '{}' missing breadth_m (T2)",
                        expected.name
                    )
                })? * f.length_to_m;
                if !approx_eq_rel_or_abs(act_d, exp_d, 1.0e-4, tol_m.max(1.0e-6)) {
                    return Err(format!(
                        "frame section '{}' depth_m (T3) mismatch (expected {:.6e} m, readback {:.6e} m)",
                        expected.name, exp_d, act_d
                    ));
                }
                if !approx_eq_rel_or_abs(act_b, exp_b, 1.0e-4, tol_m.max(1.0e-6)) {
                    return Err(format!(
                        "frame section '{}' breadth_m (T2) mismatch (expected {:.6e} m, readback {:.6e} m)",
                        expected.name, exp_b, act_b
                    ));
                }
            } else if expected.prop_type.eq_ignore_ascii_case("General")
                && !actual.prop_type.eq_ignore_ascii_case("General")
            {
                return Err(format!(
                    "frame section '{}' prop_type mismatch (expected General, readback '{}')",
                    expected.name, actual.prop_type
                ));
            }
            if let (Some(exp_mat), Some(act_mat)) = (&expected.material_name, &actual.material_name)
            {
                if act_mat != exp_mat {
                    return Err(format!(
                        "frame section '{}' material mismatch (expected '{}', readback '{}')",
                        expected.name, exp_mat, act_mat
                    ));
                }
            }
            let act_area = actual.area * f.area_to_m2;
            if !approx_eq_rel_or_abs(act_area, expected.area, 1.0e-3, 1.0e-12) {
                return Err(format!(
                    "frame section '{}' area mismatch (expected {:.6e} m2, readback {:.6e} m2)",
                    expected.name, expected.area, act_area
                ));
            }
            let act_i22 = actual.i22 * f.i4_to_m4;
            if !approx_eq_rel_or_abs(act_i22, expected.i22, 1.0e-3, 1.0e-16) {
                return Err(format!(
                    "frame section '{}' i22 mismatch (expected {:.6e} m4, readback {:.6e} m4)",
                    expected.name, expected.i22, act_i22
                ));
            }
            let act_i33 = actual.i33 * f.i4_to_m4;
            if !approx_eq_rel_or_abs(act_i33, expected.i33, 1.0e-3, 1.0e-16) {
                return Err(format!(
                    "frame section '{}' i33 mismatch (expected {:.6e} m4, readback {:.6e} m4)",
                    expected.name, expected.i33, act_i33
                ));
            }
            let act_torsion = actual.torsion * f.i4_to_m4;
            let torsion_rel_tol = if exp_is_rect { 2.0e-2 } else { 1.0e-3 };
            if !approx_eq_rel_or_abs(act_torsion, expected.torsion, torsion_rel_tol, 1.0e-16) {
                return Err(format!(
                    "frame section '{}' torsion mismatch (expected {:.6e} m4, readback {:.6e} m4)",
                    expected.name, expected.torsion, act_torsion
                ));
            }
            if !exp_is_rect {
                let act_as2 = actual.as2 * f.area_to_m2;
                if !approx_eq_rel_or_abs(act_as2, expected.as2, 1.0e-3, 1.0e-12) {
                    return Err(format!(
                        "frame section '{}' as2 mismatch (expected {:.6e} m2, readback {:.6e} m2)",
                        expected.name, expected.as2, act_as2
                    ));
                }
                let act_as3 = actual.as3 * f.area_to_m2;
                if !approx_eq_rel_or_abs(act_as3, expected.as3, 1.0e-3, 1.0e-12) {
                    return Err(format!(
                        "frame section '{}' as3 mismatch (expected {:.6e} m2, readback {:.6e} m2)",
                        expected.name, expected.as3, act_as3
                    ));
                }
            }
        }
    }

    let read_materials: std::collections::BTreeMap<&str, &cemp_structural::Sap2000RawMaterial> =
        snapshot
            .materials
            .iter()
            .map(|m| (m.name.as_str(), m))
            .collect();
    for expected in &spec.materials {
        let actual = read_materials
            .get(expected.name.as_str())
            .ok_or_else(|| format!("missing readback material '{}'", expected.name))?;
        if actual.sym_type != expected.sym_type {
            return Err(format!(
                "material '{}' sym_type mismatch (expected {}, readback {})",
                expected.name, expected.sym_type, actual.sym_type
            ));
        }
        let act_gamma = actual.unit_weight * f.unit_weight_to_nm3;
        if !approx_eq_rel_or_abs(act_gamma, expected.unit_weight, 1.0e-3, 1.0e-3) {
            return Err(format!(
                "material '{}' unit_weight mismatch (expected {:.4e} N/m3, readback {:.4e} N/m3)",
                expected.name, expected.unit_weight, act_gamma
            ));
        }
        if expected.sym_type == 0 {
            let exp_e = expected
                .e
                .ok_or_else(|| format!("spec material '{}' missing isotropic E", expected.name))?;
            let act_e = actual.e.ok_or_else(|| {
                format!("readback material '{}' missing isotropic E", expected.name)
            })? * f.stress_to_pa;
            if !approx_eq_rel_or_abs(act_e, exp_e, 1.0e-3, 1.0e-3) {
                return Err(format!(
                    "material '{}' isotropic E mismatch (expected {:.4e} Pa, readback {:.4e} Pa)",
                    expected.name, exp_e, act_e
                ));
            }
            let exp_nu = expected
                .nu
                .ok_or_else(|| format!("spec material '{}' missing isotropic nu", expected.name))?;
            let act_nu = actual.nu.ok_or_else(|| {
                format!("readback material '{}' missing isotropic nu", expected.name)
            })?;
            if !approx_eq_rel_or_abs(act_nu, exp_nu, 1.0e-3, 1.0e-6) {
                return Err(format!(
                    "material '{}' isotropic nu mismatch (expected {:.6}, readback {:.6})",
                    expected.name, exp_nu, act_nu
                ));
            }
        } else if expected.sym_type == 1 {
            let exp_eo = expected
                .e_ortho
                .ok_or_else(|| format!("spec material '{}' missing e_ortho", expected.name))?;
            let act_eo = actual
                .e_ortho
                .ok_or_else(|| format!("readback material '{}' missing e_ortho", expected.name))?;
            let exp_go = expected
                .g_ortho
                .ok_or_else(|| format!("spec material '{}' missing g_ortho", expected.name))?;
            let act_go = actual
                .g_ortho
                .ok_or_else(|| format!("readback material '{}' missing g_ortho", expected.name))?;
            let exp_nuo = expected
                .nu_ortho
                .ok_or_else(|| format!("spec material '{}' missing nu_ortho", expected.name))?;
            let act_nuo = actual
                .nu_ortho
                .ok_or_else(|| format!("readback material '{}' missing nu_ortho", expected.name))?;
            for i in 0..3 {
                let ae = act_eo[i] * f.stress_to_pa;
                if !approx_eq_rel_or_abs(ae, exp_eo[i], 1.0e-3, 1.0e-3) {
                    return Err(format!(
                        "material '{}' orthotropic E[{}] mismatch (expected {:.4e} Pa, readback {:.4e} Pa)",
                        expected.name, i + 1, exp_eo[i], ae
                    ));
                }
                let ag = act_go[i] * f.stress_to_pa;
                if !approx_eq_rel_or_abs(ag, exp_go[i], 1.0e-3, 1.0e-3) {
                    return Err(format!(
                        "material '{}' orthotropic G[{}] mismatch (expected {:.4e} Pa, readback {:.4e} Pa)",
                        expected.name, i + 1, exp_go[i], ag
                    ));
                }
                if !approx_eq_rel_or_abs(act_nuo[i], exp_nuo[i], 1.0e-3, 1.0e-6) {
                    return Err(format!(
                        "material '{}' orthotropic nu[{}] mismatch (expected {:.6}, readback {:.6})",
                        expected.name, i + 1, exp_nuo[i], act_nuo[i]
                    ));
                }
            }
        }
    }

    if !spec.mass_sources.is_empty() {
        let read_ms: std::collections::BTreeMap<&str, &cemp_structural::Sap2000RawMassSource> =
            snapshot
                .mass_sources
                .iter()
                .map(|m| (m.name.as_str(), m))
                .collect();
        for expected in &spec.mass_sources {
            let actual = read_ms
                .get(expected.name.as_str())
                .ok_or_else(|| format!("missing readback mass_source '{}'", expected.name))?;
            if actual.mass_from_elements != expected.mass_from_elements
                || actual.mass_from_masses != expected.mass_from_masses
                || actual.mass_from_loads != expected.mass_from_loads
            {
                return Err(format!(
                    "mass_source '{}' flag mismatch (expected elems={},masses={},loads={}; readback {},{},{})",
                    expected.name,
                    expected.mass_from_elements,
                    expected.mass_from_masses,
                    expected.mass_from_loads,
                    actual.mass_from_elements,
                    actual.mass_from_masses,
                    actual.mass_from_loads
                ));
            }
        }
    }

    let mut rounded_joints: Vec<(String, i64, i64, i64)> = read_joints
        .into_iter()
        .map(|(name, j)| {
            (
                name.to_string(),
                (j.x * f.length_to_m * 1_000_000.0).round() as i64,
                (j.y * f.length_to_m * 1_000_000.0).round() as i64,
                (j.z * f.length_to_m * 1_000_000.0).round() as i64,
            )
        })
        .collect();
    rounded_joints.sort_by(|a, b| a.0.cmp(&b.0));

    let hash_payload = serde_json::json!({
        "joints": rounded_joints,
        "frame_count": snapshot.frames.len(),
        "area_count": snapshot.areas.len(),
        "material_count": snapshot.materials.len(),
    })
    .to_string();
    let readback_hash = format!("{:x}", Sha256::digest(hash_payload.as_bytes()));
    Ok((readback_hash, max_coord_error_m))
}

fn verify_model_readback_against_spec(
    snapshot: &cemp_structural::Sap2000RawModelSnapshot,
    spec: &cemp_structural::Sap2000ModelBuildSpec,
    tol_m: f64,
) -> Result<(String, f64), String> {
    verify_sap2000_model_readback_against_spec(snapshot, spec, tol_m)
}

pub async fn handle_sap2000_model_apply_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &Sap2000ModelApplyParams,
) -> Result<Value, String> {
    if !params.approved {
        return Err(
            "BLOCKED (approval_required): cemp_sap2000_model_apply requires approved=true and a single-use HMAC approval_token from cemp_sap2000_model_preview."
                .to_string(),
        );
    }

    let tol_m = params.readback_tolerance_m.unwrap_or(1.0e-6);
    if !tol_m.is_finite() || tol_m <= 0.0 {
        return Err(format!(
            "Invalid readback_tolerance_m ({tol_m}): must be finite and strictly positive."
        ));
    }

    let plan = load_and_build_sap2000_model_plan(
        workspace,
        &params.model_file,
        params.extended_model_path.as_deref(),
        params.extended_model_json.as_ref(),
        params.groups.as_deref(),
        params.overwrite,
    )?;

    if plan.target_exists && !params.overwrite {
        return Err(format!(
            "BLOCKED (target_exists): SAP2000 target '{}' already exists and overwrite=false.",
            params.model_file
        ));
    }

    Sap2000AnalysisLedger::ensure_no_unresolved(workspace, &plan.resolved_model_file)?;

    SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.approval_token,
        SAP2000_MODEL_TOKEN_DOMAIN,
        &plan.plan_hash,
        None,
        None,
    )?;

    let backup_path = if !params.allow_mock_host && plan.target_exists {
        let stem = plan
            .target_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("model");
        let bak_name = format!("{stem}.pre_apply_{}.sdb.bak", uuid::Uuid::new_v4());
        let bak = plan.target_path.with_file_name(bak_name);
        std::fs::copy(&plan.target_path, &bak)
            .map_err(|e| format!("Failed to create pre-apply backup '{}': {e}", bak.display()))?;
        Some(bak)
    } else {
        None
    };
    let backup_taken = backup_path.is_some();

    let build_res = run_sap2000_capability_ext(
        workspace,
        slot,
        params.allow_mock_host,
        crate::workers::sap2000::CAP_SAP2000_MODEL_APPLY,
        PermissionScope::MutationApply,
        true,
        Some(plan.plan_hash.clone()),
        180_000,
        json!({
            "model_file": if params.allow_mock_host { params.model_file.clone() } else { plan.resolved_model_file.clone() },
            "spec": plan.spec,
            "dry_run": false,
            "overwrite": params.overwrite,
        }),
    )
    .await;

    let build_val = match build_res {
        Ok(v) => v,
        Err(err) => {
            if !params.allow_mock_host {
                restore_or_cleanup_target_sdb(
                    &plan.target_path,
                    backup_path.as_deref(),
                    plan.target_exists,
                );
            }
            return Err(err);
        }
    };

    let (readback_status, readback_hash, max_coord_error_m) =
        if params.verify_readback && !params.allow_mock_host {
            let inspect_res = run_sap2000_capability_ext(
                workspace,
                slot,
                false,
                CAP_SAP2000_MODEL_INSPECT,
                PermissionScope::ReadOnly,
                false,
                None,
                180_000,
                json!({
                    "model_file": plan.resolved_model_file,
                    "unit_preset": "n_meter_c",
                    "attach_to_running": false,
                    "process_id": Value::Null,
                    "include_model_data": true,
                }),
            )
            .await;

            let inspect_val = match inspect_res {
                Ok(v) => v,
                Err(err) => {
                    restore_or_cleanup_target_sdb(
                        &plan.target_path,
                        backup_path.as_deref(),
                        plan.target_exists,
                    );
                    return Err(format!("READBACK_INSPECT_FAILED (rolled_back): {err}"));
                }
            };

            let snapshot_val = inspect_val
                .get("model_snapshot")
                .cloned()
                .unwrap_or(Value::Null);
            let snapshot: cemp_structural::Sap2000RawModelSnapshot =
                match serde_json::from_value(snapshot_val) {
                    Ok(s) => s,
                    Err(err) => {
                        restore_or_cleanup_target_sdb(
                            &plan.target_path,
                            backup_path.as_deref(),
                            plan.target_exists,
                        );
                        return Err(format!(
                            "READBACK_SNAPSHOT_PARSE_FAILED (rolled_back): {err}"
                        ));
                    }
                };

            match verify_model_readback_against_spec(&snapshot, &plan.spec, tol_m) {
                Ok((hash, max_err)) => {
                    if let Some(bak) = &backup_path {
                        let _ = std::fs::remove_file(bak);
                    }
                    ("VERIFIED_MATCH".to_string(), Some(hash), Some(max_err))
                }
                Err(mismatch) => {
                    restore_or_cleanup_target_sdb(
                        &plan.target_path,
                        backup_path.as_deref(),
                        plan.target_exists,
                    );
                    return Err(format!("READBACK_MISMATCH (rolled_back): {mismatch}"));
                }
            }
        } else {
            if let Some(bak) = &backup_path {
                let _ = std::fs::remove_file(bak);
            }
            let status = if params.allow_mock_host {
                "SKIPPED_MOCK"
            } else {
                "SKIPPED"
            };
            (status.to_string(), None, None)
        };

    Ok(json!({
        "status": "APPLIED",
        "model_file": cemp_structural::normalize_sap2000_model_path(&plan.resolved_model_file),
        "readback_status": readback_status,
        "plan_hash": plan.plan_hash,
        "readback_hash": readback_hash,
        "max_coord_error_m": max_coord_error_m,
        "joints_written": plan.spec.joints.len(),
        "frames_written": plan.spec.frames.len(),
        "areas_written": plan.spec.areas.len(),
        "links_written": plan.spec.links.len(),
        "diaphragm_groups_written": plan.spec.diaphragm_groups.len(),
        "filtered_non_structural_contours": plan.spec.filtered_non_structural_contours,
        "sdb_sha256_after": build_val.get("sdb_sha256_after").cloned().unwrap_or(Value::Null),
        "is_mock_data": build_val.get("is_mock_data").cloned().unwrap_or(json!(params.allow_mock_host)),
        "approval_nonce_consumed": true,
        "backup_taken": backup_taken,
        "verification_level": build_val.get("verification_level").cloned().unwrap_or(json!("ContractVerified")),
    }))
}
