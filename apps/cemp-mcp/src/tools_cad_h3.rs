//! H3 MCP parameter models and thin handlers for scalable DXF & AutoCAD 2027 workflows.

use crate::tools::parse_dxf_units;
use crate::workflows::autocad_h3::{
    apply_autocad_block_xref_workflow_with_slot, apply_autocad_civil2d_workflow_with_slot,
    apply_autocad_document_workflow_with_slot, apply_autocad_drawing_set_workflow_with_slot,
    apply_autocad_edit_workflow_with_slot, apply_autocad_layer_style_workflow_with_slot,
    apply_autocad_layout_viewport_workflow_with_slot,
    inspect_autocad_annotations_and_blocks_workflow_with_slot,
    measure_and_analyze_autocad_workflow_with_slot, preview_autocad_block_xref_workflow_with_slot,
    preview_autocad_civil2d_workflow_with_slot, preview_autocad_document_workflow_with_slot,
    preview_autocad_drawing_set_workflow_with_slot, preview_autocad_edit_workflow_with_slot,
    preview_autocad_layer_style_workflow_with_slot,
    preview_autocad_layout_viewport_workflow_with_slot, qa_and_compare_autocad_workflow_with_slot,
    query_autocad_entities_workflow_with_slot, select_and_filter_autocad_workflow_with_slot,
    AutocadAnnotationsAndBlocksParams, AutocadBlockXrefApplyParams, AutocadBlockXrefPreviewParams,
    AutocadCivil2dWorkflowApplyParams, AutocadCivil2dWorkflowPreviewParams,
    AutocadDocumentApplyParams, AutocadDocumentLifecycleParams, AutocadDrawingSetApplyParams,
    AutocadDrawingSetPreviewParams, AutocadEditApplyParams, AutocadEditPreviewParams,
    AutocadLayerStyleApplyParams, AutocadLayerStylePreviewParams, AutocadLayoutViewportApplyParams,
    AutocadLayoutViewportPreviewParams, AutocadMeasureAndAnalyzeParams, AutocadQaAndCompareParams,
    AutocadQueryEntitiesParams, AutocadSelectAndFilterParams,
};
use cemp_dxf::{
    apply_dxf_batch, inspect_dxf_blocks_and_text, preview_dxf_batch, query_dxf_entities,
    DxfBatchApplyReport, DxfBatchApplyRequest, DxfBatchPreviewRequest, DxfBatchPreviewResponse,
    DxfBboxQuery, DxfBlocksAndTextReport, DxfBlocksAndTextRequest, DxfMutationOp,
    DxfPropertyFilter, DxfQueryRequest, DxfQueryResponse,
};
use cemp_project::manifest::{resolve_safe_workspace_path, ArtifactManifest, ArtifactType};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfBboxParam {
    pub min_x_m: f64,
    pub min_y_m: f64,
    pub max_x_m: f64,
    pub max_y_m: f64,
    #[serde(default)]
    pub min_z_m: Option<f64>,
    #[serde(default)]
    pub max_z_m: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfPropertyFilterParam {
    #[serde(default)]
    pub text_contains: Option<String>,
    #[serde(default)]
    pub block_name: Option<String>,
    #[serde(default)]
    pub color_index: Option<i16>,
    #[serde(default)]
    pub hatch_pattern: Option<String>,
    #[serde(default)]
    pub is_closed: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfQueryEntitiesParams {
    pub input_file: String,
    #[serde(default)]
    pub unit_override: Option<String>,
    #[serde(default)]
    pub expected_drawing_fingerprint: Option<String>,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub layers: Option<Vec<String>>,
    #[serde(default)]
    pub entity_types: Option<Vec<String>>,
    #[serde(default)]
    pub handles: Option<Vec<String>>,
    #[serde(default)]
    pub bbox: Option<DxfBboxParam>,
    #[serde(default)]
    pub property_filters: Option<DxfPropertyFilterParam>,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfBlocksAndTextParams {
    pub input_file: String,
    #[serde(default)]
    pub unit_override: Option<String>,
    #[serde(default)]
    pub expected_drawing_fingerprint: Option<String>,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub include_block_entities: bool,
    #[serde(default)]
    pub block_offset: Option<usize>,
    #[serde(default)]
    pub block_limit: Option<usize>,
    #[serde(default)]
    pub layer_offset: Option<usize>,
    #[serde(default)]
    pub layer_limit: Option<usize>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfBatchPreviewParams {
    pub input_file: String,
    #[serde(default)]
    pub unit_override: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_revision: Option<u64>,
    #[serde(default)]
    pub chunk_size: Option<usize>,
    /// Array of typed DXF mutation operation objects (`op`: `create_layer`, `set_layer_properties`, `create_line`, `create_circle`, `create_arc`, `create_lwpolyline`, `insert_block`, `create_text`, `create_dimension`, `move`, `copy`, `rotate`, `scale`, `mirror`, `offset`, `erase`, `set_properties`, plus CAD-X1 `create_point_or_divide`, `create_ellipse`, `create_spline`, `create_ray_or_xline`, `create_donut_or_solid2d`, `trim_curves`, `extend_curves`, `fillet_curves`, `chamfer_curves`, `join_curves`, `break_or_split_curve`, `explode_entities`, `polyline_edit_vertices`, `array_entities`, `overkill_and_snap_endpoints`).
    #[schemars(with = "Vec<DxfMutationOp>")]
    pub operations: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfBatchApplyParams {
    pub input_file: String,
    #[serde(default)]
    pub output_file: Option<String>,
    #[serde(default)]
    pub unit_override: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_revision: Option<u64>,
    #[serde(default)]
    pub chunk_size: Option<usize>,
    pub expected_source_fingerprint: String,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    #[schemars(with = "Vec<DxfMutationOp>")]
    pub operations: Vec<serde_json::Value>,
}

pub fn handle_dxf_query_entities(
    workspace: &Path,
    params: &DxfQueryEntitiesParams,
) -> Result<DxfQueryResponse, String> {
    let input =
        resolve_safe_workspace_path(workspace, &params.input_file).map_err(|e| e.to_string())?;
    let unit_override = parse_dxf_units(params.unit_override.as_deref())?;
    let req = DxfQueryRequest {
        unit_override,
        expected_drawing_fingerprint: params.expected_drawing_fingerprint.clone(),
        layer: params.layer.clone(),
        layers: params.layers.clone(),
        entity_types: params.entity_types.clone(),
        handles: params.handles.clone(),
        bbox: params.bbox.as_ref().map(|b| DxfBboxQuery {
            min_x_m: b.min_x_m,
            min_y_m: b.min_y_m,
            max_x_m: b.max_x_m,
            max_y_m: b.max_y_m,
            min_z_m: b.min_z_m,
            max_z_m: b.max_z_m,
        }),
        property_filters: params.property_filters.as_ref().map(|p| DxfPropertyFilter {
            text_contains: p.text_contains.clone(),
            block_name: p.block_name.clone(),
            color_index: p.color_index,
            hatch_pattern: p.hatch_pattern.clone(),
            is_closed: p.is_closed,
        }),
        offset: params.offset,
        limit: params.limit,
        ..Default::default()
    };
    query_dxf_entities(input, &req).map_err(|e| e.to_string())
}

pub fn handle_dxf_blocks_and_text_inspect(
    workspace: &Path,
    params: &DxfBlocksAndTextParams,
) -> Result<DxfBlocksAndTextReport, String> {
    let input =
        resolve_safe_workspace_path(workspace, &params.input_file).map_err(|e| e.to_string())?;
    let unit_override = parse_dxf_units(params.unit_override.as_deref())?;
    let req = DxfBlocksAndTextRequest {
        unit_override,
        expected_drawing_fingerprint: params.expected_drawing_fingerprint.clone(),
        layer: params.layer.clone(),
        include_block_entities: params.include_block_entities,
        block_offset: params.block_offset,
        block_limit: params.block_limit,
        layer_offset: params.layer_offset,
        layer_limit: params.layer_limit,
        ..Default::default()
    };
    inspect_dxf_blocks_and_text(input, &req).map_err(|e| e.to_string())
}

fn parse_dxf_ops(values: &[serde_json::Value]) -> Result<Vec<DxfMutationOp>, String> {
    let mut ops = Vec::with_capacity(values.len());
    for (i, val) in values.iter().enumerate() {
        let op: DxfMutationOp = serde_json::from_value(val.clone())
            .map_err(|e| format!("invalid DXF mutation operation[{i}]: {e}"))?;
        ops.push(op);
    }
    Ok(ops)
}

pub fn handle_dxf_batch_preview(
    workspace: &Path,
    params: &DxfBatchPreviewParams,
) -> Result<DxfBatchPreviewResponse, String> {
    let input =
        resolve_safe_workspace_path(workspace, &params.input_file).map_err(|e| e.to_string())?;
    let unit_override = parse_dxf_units(params.unit_override.as_deref())?;
    let operations = parse_dxf_ops(&params.operations)?;
    let req = DxfBatchPreviewRequest {
        unit_override,
        project_id: params.project_id.clone(),
        project_revision: params.project_revision,
        chunk_size: params.chunk_size,
        operations,
    };
    preview_dxf_batch(input, &req).map_err(|e| e.to_string())
}

pub fn handle_dxf_batch_apply(
    workspace: &Path,
    params: &DxfBatchApplyParams,
) -> Result<DxfBatchApplyReport, String> {
    let input =
        resolve_safe_workspace_path(workspace, &params.input_file).map_err(|e| e.to_string())?;
    let resolved_output = match params.output_file.as_deref() {
        Some(out) => Some(
            resolve_safe_workspace_path(workspace, out)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .into_owned(),
        ),
        None => None,
    };
    let unit_override = parse_dxf_units(params.unit_override.as_deref())?;
    let operations = parse_dxf_ops(&params.operations)?;
    let req = DxfBatchApplyRequest {
        unit_override,
        project_id: params.project_id.clone(),
        project_revision: params.project_revision,
        chunk_size: params.chunk_size,
        expected_source_fingerprint: params.expected_source_fingerprint.clone(),
        preview_token: params.preview_token.clone(),
        approved: params.approved,
        approval_reference: params.approval_reference.clone(),
        output_path: resolved_output,
        fail_on_chunk_index: None,
        operations,
    };
    let report = apply_dxf_batch(&input, Some(workspace), &req).map_err(|e| e.to_string())?;

    if report.readback_verified && workspace.join("manifest.json").is_file() {
        let rel_target = params.output_file.as_deref().unwrap_or(&params.input_file);
        let _ = ArtifactManifest::register_artifact_with_lock(
            workspace,
            rel_target,
            ArtifactType::DrawingDxf,
        );
    }

    Ok(report)
}

pub async fn handle_autocad_query_entities_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadQueryEntitiesParams,
) -> Result<serde_json::Value, String> {
    query_autocad_entities_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_annotations_and_blocks_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadAnnotationsAndBlocksParams,
) -> Result<serde_json::Value, String> {
    inspect_autocad_annotations_and_blocks_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_edit_preview_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadEditPreviewParams,
) -> Result<serde_json::Value, String> {
    preview_autocad_edit_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_edit_apply_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadEditApplyParams,
) -> Result<serde_json::Value, String> {
    apply_autocad_edit_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_document_preview_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadDocumentLifecycleParams,
) -> Result<serde_json::Value, String> {
    preview_autocad_document_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_document_apply_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadDocumentApplyParams,
) -> Result<serde_json::Value, String> {
    apply_autocad_document_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_measure_and_analyze_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadMeasureAndAnalyzeParams,
) -> Result<serde_json::Value, String> {
    measure_and_analyze_autocad_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_qa_and_compare_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadQaAndCompareParams,
) -> Result<serde_json::Value, String> {
    qa_and_compare_autocad_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_layer_style_preview_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadLayerStylePreviewParams,
) -> Result<serde_json::Value, String> {
    preview_autocad_layer_style_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_layer_style_apply_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadLayerStyleApplyParams,
) -> Result<serde_json::Value, String> {
    apply_autocad_layer_style_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_block_xref_preview_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadBlockXrefPreviewParams,
) -> Result<serde_json::Value, String> {
    preview_autocad_block_xref_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_block_xref_apply_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadBlockXrefApplyParams,
) -> Result<serde_json::Value, String> {
    apply_autocad_block_xref_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_select_and_filter_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadSelectAndFilterParams,
) -> Result<serde_json::Value, String> {
    select_and_filter_autocad_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_layout_viewport_preview_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadLayoutViewportPreviewParams,
) -> Result<serde_json::Value, String> {
    preview_autocad_layout_viewport_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_layout_viewport_apply_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadLayoutViewportApplyParams,
) -> Result<serde_json::Value, String> {
    apply_autocad_layout_viewport_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_civil2d_preview_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadCivil2dWorkflowPreviewParams,
) -> Result<serde_json::Value, String> {
    preview_autocad_civil2d_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_civil2d_apply_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadCivil2dWorkflowApplyParams,
) -> Result<serde_json::Value, String> {
    apply_autocad_civil2d_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_drawing_set_preview_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadDrawingSetPreviewParams,
) -> Result<serde_json::Value, String> {
    preview_autocad_drawing_set_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_drawing_set_apply_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadDrawingSetApplyParams,
) -> Result<serde_json::Value, String> {
    apply_autocad_drawing_set_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}
