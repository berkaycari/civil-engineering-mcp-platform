//! H3 AutoCAD 2027 MCP Workflows: scalable entity queries, block/annotation/layout/xref inspection,
//! chunked editing preview/apply, and document/sheet lifecycle preview/apply.

use crate::tools::parse_dxf_units;
use crate::workers::autocad::{
    locate_autocad_worker_exe, AUTOCAD_WORKER_ID, CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
    CAP_AUTOCAD_DOCUMENT_APPLY, CAP_AUTOCAD_DOCUMENT_PREVIEW, CAP_AUTOCAD_DRAWING_EDIT_APPLY,
    CAP_AUTOCAD_DRAWING_EDIT_PREVIEW, CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE,
    CAP_AUTOCAD_DRAWING_QA_AND_COMPARE, CAP_AUTOCAD_DRAWING_QUERY_ENTITIES,
};
use crate::workers::runtime::{PersistentWorkerSlot, WorkerExecutionRequest};
use crate::workflows::autocad::{acquire_autocad_runtime, AutocadWorkflowError};
use cemp_adapter_api::{OperationContext, OperationState, PermissionContext, PermissionScope};
use cemp_geometry::topology2d::{ExtendMode, OsnapKind};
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
    // CAD-X1 fields (must match AutoCadEditOpDto verbatim)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along_curve_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equal_segments: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_block_to_tangent: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major_axis: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_points: Option<Vec<Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_points: Option<Vec<Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knots: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub degree: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_tangent: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_tangent: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction_vector: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner_diameter: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_diameter: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corners: Option<Vec<Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_curve_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner_hole_curve_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_source_curves: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cutting_edge_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary_edge_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick_point: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_selector: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim_inputs: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_pick_point: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_pick_point: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_1: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fuzz_tolerance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_1: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_2: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub convert_attributes_to_text: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertex_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulge: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constant_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simplify_tolerance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub array_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_spacing: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_spacing: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_count: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotate_items: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_collinear_overlaps: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snap_micro_gaps: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_snap_gap: Option<f64>,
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

fn default_measure_action() -> String {
    "compute_intersections_and_osnaps".to_string()
}

fn default_qa_action() -> String {
    "topology_gaps_overlaps_and_collisions".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadMeasureAndAnalyzeParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    /// Optional workspace-contained DXF path for headless fallback analysis without live AutoCAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxf_fallback_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
    #[serde(default = "default_measure_action")]
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extend_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub osnap_kinds: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_point: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f64>,
}

impl Default for AutocadMeasureAndAnalyzeParams {
    fn default() -> Self {
        Self {
            instance_id: None,
            document_id: None,
            dxf_fallback_path: None,
            unit_override: None,
            action: default_measure_action(),
            handles: None,
            layer: None,
            extend_mode: None,
            osnap_kinds: None,
            reference_point: None,
            tolerance: None,
        }
    }
}

#[derive(Serialize)]
struct AutocadMeasureAndAnalyzeWorkerRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    instance_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_id: Option<&'a str>,
    action: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    handles: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extend_mode: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    osnap_kinds: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference_point: Option<&'a Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tolerance: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadQaAndCompareParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    /// Optional workspace-contained DXF path for headless fallback QA audit without live AutoCAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxf_fallback_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
    #[serde(default = "default_qa_action")]
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_tolerance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_min_tolerance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_max_threshold: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overshoot_max_length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_annotation_collisions: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i32>,
}

impl Default for AutocadQaAndCompareParams {
    fn default() -> Self {
        Self {
            instance_id: None,
            document_id: None,
            dxf_fallback_path: None,
            unit_override: None,
            action: default_qa_action(),
            layer: None,
            duplicate_tolerance: None,
            gap_min_tolerance: None,
            gap_max_threshold: None,
            overshoot_max_length: None,
            check_annotation_collisions: None,
            limit: None,
        }
    }
}

#[derive(Serialize)]
struct AutocadQaAndCompareWorkerRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    instance_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_id: Option<&'a str>,
    action: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duplicate_tolerance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gap_min_tolerance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gap_max_threshold: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    overshoot_max_length: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    check_annotation_collisions: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<i32>,
}

fn parse_extend_mode(raw: Option<&str>) -> Result<ExtendMode, AutocadWorkflowError> {
    match raw {
        None | Some("none") => Ok(ExtendMode::None),
        Some("extend_first") => Ok(ExtendMode::ExtendFirst),
        Some("extend_both") => Ok(ExtendMode::ExtendBoth),
        Some(other) => Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
            format!("extend_mode must be 'none', 'extend_first', or 'extend_both', got '{other}'"),
        )),
    }
}

fn parse_osnap_kinds(kinds: Option<&[String]>) -> Result<Vec<OsnapKind>, AutocadWorkflowError> {
    let mut parsed = Vec::new();
    for raw in kinds.unwrap_or(&[]) {
        let kind = match raw.to_ascii_lowercase().as_str() {
            "endpoint" => OsnapKind::Endpoint,
            "midpoint" => OsnapKind::Midpoint,
            "center" => OsnapKind::Center,
            "quadrant" => OsnapKind::Quadrant,
            "nearest" => OsnapKind::Nearest,
            "perpendicular" => OsnapKind::Perpendicular,
            "tangent" => OsnapKind::Tangent,
            _ => {
                return Err(AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                    format!("unsupported osnap_kind '{raw}'"),
                ))
            }
        };
        parsed.push(kind);
    }
    Ok(parsed)
}

pub async fn measure_and_analyze_autocad_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadMeasureAndAnalyzeParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if params.action != "compute_intersections_and_osnaps" {
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
            format!("Unsupported measure action '{}'", params.action),
        ));
    }

    if let Some(ref raw_dxf) = params.dxf_fallback_path {
        if let Some(ref hs) = params.handles {
            if hs.iter().any(|h| h.trim().is_empty()) {
                return Err(AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                    "handles cannot contain empty strings.".into(),
                ));
            }
        }
        let extend_mode = parse_extend_mode(params.extend_mode.as_deref())?;
        let osnaps = parse_osnap_kinds(params.osnap_kinds.as_deref())?;
        let ref_pt = match &params.reference_point {
            None => None,
            Some(v) => {
                if v.len() < 2 || v.len() > 3 || v.iter().any(|x| !x.is_finite()) {
                    return Err(AutocadWorkflowError::OperationFailed(
                        CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                        "reference_point must have 2 or 3 finite numbers.".into(),
                    ));
                }
                Some([v[0], v[1]])
            }
        };
        let tol = params.tolerance.unwrap_or(1e-6);
        if !tol.is_finite() || tol <= 0.0 {
            return Err(AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                "tolerance must be finite and > 0.".into(),
            ));
        }

        let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                e,
            )
        })?;
        let report = cemp_dxf::analyze_dxf_intersections_and_osnaps(
            &safe_dxf,
            unit_override,
            params.handles.as_deref().unwrap_or(&[]),
            params.layer.as_deref(),
            extend_mode,
            &osnaps,
            ref_pt,
            tol,
        )
        .map_err(|e| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                e.to_string(),
            )
        })?;
        return serde_json::to_value(report)
            .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()));
    }

    let worker_payload = AutocadMeasureAndAnalyzeWorkerRequest {
        instance_id: params.instance_id.as_deref(),
        document_id: params.document_id.as_deref(),
        action: &params.action,
        handles: params.handles.as_ref(),
        layer: params.layer.as_deref(),
        extend_mode: params.extend_mode.as_deref(),
        osnap_kinds: params.osnap_kinds.as_ref(),
        reference_point: params.reference_point.as_ref(),
        tolerance: params.tolerance,
    };
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE,
        PermissionContext {
            granted_scope: PermissionScope::ReadOnly,
            approved: false,
            approval_reference: None,
        },
        30_000,
        &worker_payload,
    )
    .await
}

pub async fn qa_and_compare_autocad_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadQaAndCompareParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if params.action != "topology_gaps_overlaps_and_collisions" {
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
            format!("Unsupported QA action '{}'", params.action),
        ));
    }

    if let Some(ref raw_dxf) = params.dxf_fallback_path {
        let limit_i32 = params.limit.unwrap_or(200);
        if !(1..=2000).contains(&limit_i32) {
            return Err(AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
                format!("limit must be in 1..=2000, got {limit_i32}"),
            ));
        }
        let dup_tol = params.duplicate_tolerance.unwrap_or(1e-4);
        let gap_min = params.gap_min_tolerance.unwrap_or(1e-6);
        let gap_max = params.gap_max_threshold.unwrap_or(0.01);
        let overshoot_max = params.overshoot_max_length.unwrap_or(0.25);
        if !dup_tol.is_finite() || dup_tol <= 0.0 {
            return Err(AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
                "duplicate_tolerance must be finite and > 0.".into(),
            ));
        }
        if !gap_min.is_finite() || gap_min < 0.0 {
            return Err(AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
                "gap_min_tolerance must be finite and >= 0.".into(),
            ));
        }
        if !gap_max.is_finite() || gap_max <= 0.0 {
            return Err(AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
                "gap_max_threshold must be finite and > 0.".into(),
            ));
        }
        if !overshoot_max.is_finite() || overshoot_max < 0.0 {
            return Err(AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
                "overshoot_max_length must be finite and >= 0.".into(),
            ));
        }

        let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
            AutocadWorkflowError::OperationFailed(CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(), e)
        })?;
        let report = cemp_dxf::audit_dxf_topology_gaps_overlaps_and_collisions(
            &safe_dxf,
            unit_override,
            params.layer.as_deref(),
            dup_tol,
            gap_min,
            gap_max,
            overshoot_max,
            params.check_annotation_collisions.unwrap_or(true),
            limit_i32 as usize,
        )
        .map_err(|e| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
                e.to_string(),
            )
        })?;
        return serde_json::to_value(report)
            .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()));
    }

    let worker_payload = AutocadQaAndCompareWorkerRequest {
        instance_id: params.instance_id.as_deref(),
        document_id: params.document_id.as_deref(),
        action: &params.action,
        layer: params.layer.as_deref(),
        duplicate_tolerance: params.duplicate_tolerance,
        gap_min_tolerance: params.gap_min_tolerance,
        gap_max_threshold: params.gap_max_threshold,
        overshoot_max_length: params.overshoot_max_length,
        check_annotation_collisions: params.check_annotation_collisions,
        limit: params.limit,
    };
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_DRAWING_QA_AND_COMPARE,
        PermissionContext {
            granted_scope: PermissionScope::ReadOnly,
            approved: false,
            approval_reference: None,
        },
        30_000,
        &worker_payload,
    )
    .await
}
