//! H3 AutoCAD 2027 MCP Workflows: scalable entity queries, block/annotation/layout/xref inspection,
//! chunked editing preview/apply, and document/sheet lifecycle preview/apply.

use crate::workers::autocad::{
    locate_autocad_worker_exe, AUTOCAD_WORKER_ID, CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
    CAP_AUTOCAD_DOCUMENT_APPLY, CAP_AUTOCAD_DOCUMENT_PREVIEW, CAP_AUTOCAD_DRAWING_EDIT_APPLY,
    CAP_AUTOCAD_DRAWING_EDIT_PREVIEW, CAP_AUTOCAD_DRAWING_QUERY_ENTITIES,
};
use crate::workers::runtime::{PersistentWorkerSlot, WorkerExecutionRequest};
use crate::workflows::autocad::{acquire_autocad_runtime, AutocadWorkflowError};
use cemp_adapter_api::{OperationContext, OperationState, PermissionContext, PermissionScope};
use cemp_project::manifest::{resolve_safe_workspace_path, ArtifactManifest, ArtifactType};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadBboxFilterParams {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_z: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_z: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadQueryEntitiesParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<AutocadBboxFilterParams>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_contains: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_drawing_state_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadAnnotationsAndBlocksParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_offset: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_limit: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_offset: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_limit: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadEditPolylineVertexParams {
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulge: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadEditOpParams {
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_index: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linetype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineweight: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_frozen: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_locked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_off: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_angle_rad: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_angle_rad: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertices: Option<Vec<AutocadEditPolylineVertexParams>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_closed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insertion_point: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimension_subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_point: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factor: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_p1: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_p2: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erase_source: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_distance: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadEditPreviewParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk_size: Option<i32>,
    pub operations: Vec<AutocadEditOpParams>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadEditApplyParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    pub document_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk_size: Option<i32>,
    pub expected_drawing_state_digest: String,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fail_on_chunk_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inject_readback_mismatch_target: Option<String>,
    pub operations: Vec<AutocadEditOpParams>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadLayoutConfigParams {
    pub layout_name: String,
    #[serde(default = "default_true")]
    pub activate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot_device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_media_name: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadDocumentLifecycleParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<AutocadLayoutConfigParams>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix_errors: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadDocumentApplyParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    pub document_id: String,
    pub expected_drawing_state_digest: String,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    pub request: AutocadDocumentLifecycleParams,
}

async fn execute_autocad_worker_json<P: Serialize>(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    capability_id: &str,
    permission_context: PermissionContext,
    timeout_ms: u64,
    payload: &P,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if !cfg!(windows) {
        return Err(AutocadWorkflowError::UnsupportedPlatform(
            "AutoCAD integration requires Windows/x86_64 host platform.".into(),
        ));
    }

    let worker_exe =
        locate_autocad_worker_exe().ok_or(AutocadWorkflowError::WorkerExecutableNotFound)?;
    let mut runtime = acquire_autocad_runtime(workspace, &worker_exe, slot).await?;

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            operation_id: format!("op-h3-{}", uuid::Uuid::new_v4()),
            capability_id: capability_id.to_string(),
            operation_context: OperationContext::default(),
            permission_context,
            timeout_ms,
            payload: serde_json::to_value(payload)
                .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?,
        })
        .await
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

    runtime
        .finish_ephemeral(AUTOCAD_WORKER_ID, "normal completion")
        .await;

    if outcome.state != OperationState::Succeeded {
        let msg = outcome
            .error
            .map(|err| format!("{}: {}", err.code, err.message))
            .unwrap_or_else(|| "AutoCAD worker operation failed.".into());
        return Err(AutocadWorkflowError::OperationFailed(
            capability_id.to_string(),
            msg,
        ));
    }

    outcome
        .data
        .ok_or_else(|| AutocadWorkflowError::Serialization("Missing worker response data".into()))
}

pub async fn query_autocad_entities_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadQueryEntitiesParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_DRAWING_QUERY_ENTITIES,
        PermissionContext {
            granted_scope: PermissionScope::ReadOnly,
            approved: false,
            approval_reference: None,
        },
        30_000,
        params,
    )
    .await
}

pub async fn inspect_autocad_annotations_and_blocks_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadAnnotationsAndBlocksParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
        PermissionContext {
            granted_scope: PermissionScope::ReadOnly,
            approved: false,
            approval_reference: None,
        },
        30_000,
        params,
    )
    .await
}

pub async fn preview_autocad_edit_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadEditPreviewParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_DRAWING_EDIT_PREVIEW,
        PermissionContext {
            granted_scope: PermissionScope::MutationPreview,
            approved: false,
            approval_reference: None,
        },
        30_000,
        params,
    )
    .await
}

pub async fn apply_autocad_edit_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadEditApplyParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if !params.approved {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approved=true is required for cemp_autocad_edit_apply".into(),
        ));
    }
    if params.approval_reference.trim().is_empty() {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approval_reference cannot be empty".into(),
        ));
    }

    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_DRAWING_EDIT_APPLY,
        PermissionContext {
            granted_scope: PermissionScope::MutationApply,
            approved: true,
            approval_reference: Some(params.approval_reference.clone()),
        },
        60_000,
        params,
    )
    .await
}

fn contain_document_lifecycle_path(
    workspace: &Path,
    req: &AutocadDocumentLifecycleParams,
) -> Result<AutocadDocumentLifecycleParams, AutocadWorkflowError> {
    let mut resolved = req.clone();
    if let Some(ref raw_path) = req.file_path {
        let safe = resolve_safe_workspace_path(workspace, raw_path)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        resolved.file_path = Some(safe.to_string_lossy().into_owned());
    }
    Ok(resolved)
}

pub async fn preview_autocad_document_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadDocumentLifecycleParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    let contained = contain_document_lifecycle_path(workspace, params)?;
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_DOCUMENT_PREVIEW,
        PermissionContext {
            granted_scope: PermissionScope::MutationPreview,
            approved: false,
            approval_reference: None,
        },
        30_000,
        &contained,
    )
    .await
}

pub async fn apply_autocad_document_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadDocumentApplyParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if !params.approved {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approved=true is required for cemp_autocad_document_apply".into(),
        ));
    }
    if params.approval_reference.trim().is_empty() {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approval_reference cannot be empty".into(),
        ));
    }

    let mut contained = params.clone();
    contained.request = contain_document_lifecycle_path(workspace, &params.request)?;

    let value = execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_DOCUMENT_APPLY,
        PermissionContext {
            granted_scope: PermissionScope::MutationApply,
            approved: true,
            approval_reference: Some(params.approval_reference.clone()),
        },
        60_000,
        &contained,
    )
    .await?;

    // Register saved/plotted deliverable in manifest when manifest.json exists
    if let Some(out_path) = value.get("output_path").and_then(|v| v.as_str()) {
        if workspace.join("manifest.json").is_file() {
            let p = Path::new(out_path);
            if let Ok(rel) = p.strip_prefix(workspace) {
                let art_type = if contained.request.action == "plot_pdf" {
                    ArtifactType::ReportPdf
                } else {
                    ArtifactType::DrawingDwg
                };
                let _ = ArtifactManifest::register_artifact_with_lock(
                    workspace,
                    &rel.to_string_lossy(),
                    art_type,
                );
            }
        }
    }

    Ok(value)
}
