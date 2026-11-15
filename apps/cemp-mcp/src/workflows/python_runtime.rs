//! MCP workflow handlers and trusted runtime initialization for the M8 Python worker runtime.

use cemp_python_runtime::{
    codes, PythonRuntimeConfig, PythonRuntimeError, PythonRuntimeInfo, PythonWorkerCapability,
    PythonWorkerHealth, PythonWorkerManager, PythonWorkerManifest,
};
use rmcp::{
    model::{CallToolResult, Content},
    ErrorData as McpError,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Parameters for `cemp_python_runtime_info`.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PythonRuntimeInfoParams {
    /// Force re-probing interpreter candidates instead of returning cached discovery metadata.
    #[serde(default)]
    pub refresh: Option<bool>,
}

/// Parameters for `cemp_python_list_capabilities`.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PythonListCapabilitiesParams {
    /// Optional worker ID filter (e.g. 'cemp-python-core' or 'cemp-python-scientific').
    #[serde(default)]
    pub worker_id: Option<String>,
    /// Force refreshing interpreter package discovery before computing availability.
    #[serde(default)]
    pub refresh: Option<bool>,
}

/// Parameters for `cemp_python_worker_execute`.
///
/// Only pre-registered trusted operations may be invoked; client-supplied interpreter paths,
/// scripts, modules, or shell commands are strictly forbidden.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PythonWorkerExecuteParams {
    /// Registered operation identifier (e.g. 'cemp.parametric.rectangular_section.v1').
    pub operation_id: String,
    /// Structured JSON object matching the operation's declared input schema.
    #[serde(default)]
    pub payload: Option<Value>,
    /// Optional expected worker_id assertion.
    #[serde(default)]
    pub worker_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PythonCapabilitiesResponse {
    pub runtime_available: bool,
    pub selected_python_version: Option<String>,
    pub workers: Vec<PythonWorkerManifest>,
    pub capabilities: Vec<PythonWorkerCapability>,
}

#[derive(Debug, Serialize)]
pub struct PythonRuntimeInfoResponse {
    pub runtime: PythonRuntimeInfo,
    pub worker_health: Vec<PythonWorkerHealth>,
}

/// Resolves trusted host Python runtime configuration for a CEMP MCP workspace.
pub fn resolve_default_python_config(workspace: &Path) -> PythonRuntimeConfig {
    let worker_root = locate_trusted_worker_root(workspace);
    let mut cfg = PythonRuntimeConfig::for_worker_root(&worker_root);

    let workspace_venv = workspace.join(".venv");
    if workspace_venv.is_dir() && !cfg.managed_venv_dirs.contains(&workspace_venv) {
        cfg.managed_venv_dirs.push(workspace_venv);
    }

    if let Ok(explicit_env) = std::env::var("CEMP_PYTHON_EXECUTABLE") {
        let trimmed = explicit_env.trim();
        if !trimmed.is_empty() {
            cfg.explicit_interpreter = Some(PathBuf::from(trimmed));
        }
    }

    if let Ok(disable_env) = std::env::var("CEMP_PYTHON_DISABLE_EXECUTION") {
        let trimmed = disable_env.trim().to_ascii_lowercase();
        if trimmed == "1" || trimmed == "true" || trimmed == "yes" {
            cfg.allow_execution = false;
        }
    }

    cfg
}

fn locate_trusted_worker_root(workspace: &Path) -> PathBuf {
    if let Ok(env_root) = std::env::var("CEMP_PYTHON_WORKER_ROOT") {
        let trimmed = env_root.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.join("run_worker.py").is_file() {
                return p;
            }
        }
    }

    let ws_candidate = workspace.join("workers").join("python-runtime");
    if ws_candidate.join("run_worker.py").is_file() {
        return ws_candidate;
    }

    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent();
        while let Some(current) = dir {
            let candidate = current.join("workers").join("python-runtime");
            if candidate.join("run_worker.py").is_file() {
                return candidate;
            }
            dir = current.parent();
        }
    }

    let manifest_fallback = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("workers")
        .join("python-runtime");
    if manifest_fallback.join("run_worker.py").is_file() {
        return manifest_fallback;
    }

    ws_candidate
}

pub async fn handle_python_runtime_info(
    manager: &PythonWorkerManager,
    params: &PythonRuntimeInfoParams,
) -> Result<CallToolResult, McpError> {
    let refresh = params.refresh.unwrap_or(false);
    let runtime = manager.inspect_runtime(refresh).await;
    let worker_health = manager.all_worker_health().await;
    let resp = PythonRuntimeInfoResponse {
        runtime,
        worker_health,
    };
    let text = serde_json::to_string_pretty(&resp)
        .map_err(|e| McpError::internal_error(format!("Serialization failed: {e}"), None))?;
    Ok(CallToolResult::success(vec![Content::text(text)]))
}

pub async fn handle_python_list_capabilities(
    manager: &PythonWorkerManager,
    params: &PythonListCapabilitiesParams,
) -> Result<CallToolResult, McpError> {
    let refresh = params.refresh.unwrap_or(false);
    let (info, mut workers) = manager.list_manifests(refresh).await;
    let pkgs = info.selected_interpreter.as_ref().map(|i| &i.packages);
    let mut capabilities = manager.registry().list_capabilities(pkgs, info.available);

    if let Some(filter_id) = &params.worker_id {
        if manager.registry().get_worker(filter_id).is_none() {
            let err = PythonRuntimeError::new(
                codes::ERR_PYTHON_WORKER_NOT_FOUND,
                format!("Python worker '{}' is not registered", filter_id),
                false,
                Some("Omit worker_id or specify 'cemp-python-core' / 'cemp-python-scientific'."),
            );
            return encode_python_error(&err);
        }
        workers.retain(|w| w.worker_id == *filter_id);
        capabilities.retain(|c| c.worker_id == *filter_id);
    }

    let resp = PythonCapabilitiesResponse {
        runtime_available: info.available,
        selected_python_version: info.selected_interpreter.map(|i| i.version.to_string()),
        workers,
        capabilities,
    };
    let text = serde_json::to_string_pretty(&resp)
        .map_err(|e| McpError::internal_error(format!("Serialization failed: {e}"), None))?;
    Ok(CallToolResult::success(vec![Content::text(text)]))
}

pub async fn handle_python_worker_execute(
    manager: &PythonWorkerManager,
    params: &PythonWorkerExecuteParams,
) -> Result<CallToolResult, McpError> {
    if let Some(expected_worker) = &params.worker_id {
        match manager.registry().resolve_operation(&params.operation_id) {
            Ok((spec, _)) if spec.worker_id != *expected_worker => {
                let err = PythonRuntimeError::new(
                    codes::ERR_PYTHON_REQUEST_INVALID,
                    format!(
                        "Operation '{}' belongs to worker '{}', not requested worker '{}'",
                        params.operation_id, spec.worker_id, expected_worker
                    ),
                    false,
                    None,
                );
                return encode_python_error(&err);
            }
            Err(e) => return encode_python_error(&e),
            Ok(_) => {}
        }
    }

    let payload = params.payload.clone().unwrap_or_else(|| json!({}));
    match manager.execute(&params.operation_id, payload).await {
        Ok(res) => {
            let out = json!({
                "status": "success",
                "worker_id": res.worker_id,
                "operation_id": res.operation_id,
                "request_id": res.request_id,
                "correlation_id": res.correlation_id,
                "verification_state": res.verification_state,
                "adapter_verification_level": res.adapter_verification_level,
                "reused_worker": res.reused_worker,
                "duration_ms": res.duration_ms,
                "result": res.result,
                "diagnostics": res.diagnostics,
                "provenance": res.provenance,
            });
            let text = serde_json::to_string_pretty(&out).map_err(|e| {
                McpError::internal_error(format!("Serialization failed: {e}"), None)
            })?;
            Ok(CallToolResult::success(vec![Content::text(text)]))
        }
        Err(err) => encode_python_error(&err),
    }
}

fn encode_python_error(err: &PythonRuntimeError) -> Result<CallToolResult, McpError> {
    let body = json!({
        "status": "error",
        "error": err,
        "verification_state": "RequiresEngineeringReview",
    });
    let text = serde_json::to_string_pretty(&body).unwrap_or_else(|_| err.to_string());
    Ok(CallToolResult::error(vec![Content::text(text)]))
}
