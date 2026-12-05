//! H3 AutoCAD 2027 MCP Workflows: scalable entity queries, block/annotation/layout/xref inspection,
//! chunked editing preview/apply, and document/sheet lifecycle preview/apply.

use crate::tools::parse_dxf_units;
use crate::workers::autocad::{
    locate_autocad_worker_exe, AUTOCAD_WORKER_ID, CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
    CAP_AUTOCAD_BLOCK_XREF_APPLY, CAP_AUTOCAD_BLOCK_XREF_PREVIEW, CAP_AUTOCAD_DOCUMENT_APPLY,
    CAP_AUTOCAD_DOCUMENT_PREVIEW, CAP_AUTOCAD_DRAWING_EDIT_APPLY, CAP_AUTOCAD_DRAWING_EDIT_PREVIEW,
    CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE, CAP_AUTOCAD_DRAWING_QA_AND_COMPARE,
    CAP_AUTOCAD_DRAWING_QUERY_ENTITIES, CAP_AUTOCAD_LAYER_STYLE_APPLY,
    CAP_AUTOCAD_LAYER_STYLE_PREVIEW, CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY,
    CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW, CAP_AUTOCAD_SELECT_AND_FILTER,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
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
    // CAD-X3 fields (must match AutoCadEditOpDto verbatim)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub where_filter: Option<cemp_dxf::DxfSelectionFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_match_count: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_resolved_handles_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_action: Option<cemp_dxf::DxfModifyWhereAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_frame: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_behind_target_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary_vertices: Option<Vec<Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc_chord_length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision_tag_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_position: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace_with: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_regex: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strip_mtext_inline_formatting: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim_whitespace: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_dimension_prefix_suffix: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_filter: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scopes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justification_or_attachment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_mask_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_scale_factor: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_aci_color: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertex_or_origin: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_2_start: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_2_end: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc_line_point: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dim_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dim_chain_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_polyline_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_direction_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_line_offset: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_spacing: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow_points: Option<Vec<Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing_point: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dogleg_length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_frame_box: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_block_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mleader_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_arrow_points: Option<Vec<Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove_leader_line_indices: Option<Vec<i32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_rows: Option<Vec<Vec<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_widths: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_ranges: Option<Vec<cemp_dxf::DxfTableMergeRange>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_patches: Option<Vec<AutocadTableCellPatchParams>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_rows_at_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_rows_count: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_rows_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_rows_at_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_rows_count: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_boundary_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner_island_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub associative: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_pt: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reassociate_hatch: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_points: Option<Vec<Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detect_islands: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wipeout_frame_mode: Option<i32>,
    // PR-10 bounded 3D extruded solid authoring
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinate_system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_elevation_z: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extrusion_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper_angle_deg: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadTableCellPatchParams {
    pub row: usize,
    pub col: usize,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_height: Option<f64>,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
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
    // CAD-X2 (#01-#07) extended fields matching AutoCadDocumentLifecycleRequest verbatim
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keywords: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_saved_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hyperlink_base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_properties_upsert: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_properties_remove: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insunits: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measurement_system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linear_display_format: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linear_precision: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angular_display_format: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angular_precision: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits_min: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits_max: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limcheck: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variable_names: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sysvar_updates: Option<BTreeMap<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_per_layer_extents: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outlier_iqr_multiplier: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_after_create: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purge_unreferenced: Option<bool>,
    // CAD-X4 (#68) named_view_manage fields
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_center: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_bbox: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub associated_layer_state: Option<String>,
    // CAD-X6 (#84) checkpoint_manage fields
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_target_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_root: Option<String>,
    /// Optional workspace DXF fallback path (never forwarded to C# worker).
    #[serde(default, skip_serializing)]
    pub dxf_fallback_path: Option<String>,
    #[serde(default, skip_serializing)]
    pub unit_override: Option<String>,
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
    validate_edit_ops_pr10(&params.operations, CAP_AUTOCAD_DRAWING_EDIT_PREVIEW)?;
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
    validate_edit_ops_pr10(&params.operations, CAP_AUTOCAD_DRAWING_EDIT_APPLY)?;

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

fn validate_allowed_sysvar_name(name: &str) -> Result<(), AutocadWorkflowError> {
    let allowed = cemp_dxf::ALLOWED_DRAFTING_SYSVARS
        .iter()
        .any(|(k, _, _, _)| k.eq_ignore_ascii_case(name));
    if !allowed {
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
            format!(
                "ERR_FORBIDDEN_SYSVAR: system variable '{name}' is outside CEMP's safe drafting whitelist."
            ),
        ));
    }
    Ok(())
}

fn contain_document_lifecycle_path(
    workspace: &Path,
    req: &AutocadDocumentLifecycleParams,
) -> Result<AutocadDocumentLifecycleParams, AutocadWorkflowError> {
    if let Some(ref names) = req.variable_names {
        for n in names {
            validate_allowed_sysvar_name(n)?;
        }
    }
    if let Some(ref updates) = req.sysvar_updates {
        for k in updates.keys() {
            validate_allowed_sysvar_name(k)?;
        }
    }

    let mut resolved = req.clone();
    resolved.dxf_fallback_path = None;
    resolved.unit_override = None;

    if let Some(ref raw_path) = req.file_path {
        let safe = resolve_safe_workspace_path(workspace, raw_path)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        resolved.file_path = Some(safe.to_string_lossy().into_owned());
    }
    if req.action == "checkpoint_manage" {
        resolved.workspace_root = Some(workspace.display().to_string());
        if let Some(ref raw_restore) = req.restore_target_path {
            let safe_restore = resolve_safe_workspace_path(workspace, raw_restore)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
            resolved.restore_target_path = Some(safe_restore.to_string_lossy().into_owned());
        }
    }
    if let Some(ref raw_tpl) = req.template_file_path {
        let safe = resolve_safe_workspace_path(workspace, raw_tpl)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        resolved.template_file_path = Some(safe.to_string_lossy().into_owned());
    }
    if let Some(ref raw_src) = req.source_file_path {
        let safe = resolve_safe_workspace_path(workspace, raw_src)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        resolved.source_file_path = Some(safe.to_string_lossy().into_owned());
    }

    if req.action == "recover_and_verify" {
        match (
            resolved.source_file_path.as_deref(),
            resolved.file_path.as_deref(),
        ) {
            (Some(src), Some(dst)) if src.eq_ignore_ascii_case(dst) => {
                return Err(AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
                    "ERR_PROTECTED_SOURCE_FILE: recovered output file_path must differ from source_file_path.".into(),
                ));
            }
            (None, _) => {
                return Err(AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
                    "ERR_MISSING_SOURCE_PATH: recover_and_verify requires source_file_path.".into(),
                ));
            }
            (_, None) => {
                return Err(AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
                    "ERR_MISSING_FILE_PATH: recover_and_verify requires output file_path.".into(),
                ));
            }
            _ => {}
        }
    }

    Ok(resolved)
}

pub async fn preview_autocad_document_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadDocumentLifecycleParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if params.action == "extents_and_limits_inspect" {
        if let Some(ref raw_dxf) = params.dxf_fallback_path {
            let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
            let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
                AutocadWorkflowError::OperationFailed(CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(), e)
            })?;
            let report = cemp_dxf::inspect_dxf_extents_and_outliers(
                &safe_dxf,
                unit_override,
                params.include_per_layer_extents.unwrap_or(false),
                params.outlier_iqr_multiplier,
            )
            .map_err(|e| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
                    e.to_string(),
                )
            })?;
            return serde_json::to_value(report)
                .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()));
        }
    }

    if params.action == "named_view_manage" {
        if let Some(ref raw_dxf) = params.dxf_fallback_path {
            let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
            let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
                AutocadWorkflowError::OperationFailed(CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(), e)
            })?;
            let op = build_dxf_named_view_op(params)?;
            let preview = cemp_dxf::preview_dxf_batch(
                &safe_dxf,
                &cemp_dxf::DxfBatchPreviewRequest {
                    unit_override,
                    project_id: params.project_id.clone(),
                    project_revision: params
                        .project_revision
                        .as_deref()
                        .and_then(|s| s.parse::<u64>().ok()),
                    chunk_size: None,
                    operations: vec![op],
                },
            )
            .map_err(|e| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
                    e.to_string(),
                )
            })?;
            let named_views =
                cemp_dxf::list_dxf_named_views(&safe_dxf, unit_override).map_err(|e| {
                    AutocadWorkflowError::OperationFailed(
                        CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
                        e.to_string(),
                    )
                })?;
            return Ok(serde_json::json!({
                "mode": "dxf_fallback",
                "action": "named_view_manage",
                "drawing_fingerprint": preview.source_fingerprint,
                "preview_token": preview.preview_token,
                "plan_sha256": preview.plan_sha256,
                "diff_summary": preview.diff_summary,
                "named_views": named_views,
            }));
        }
    }

    if params.action == "checkpoint_manage" {
        if let Some(ref raw_dxf) = params.dxf_fallback_path {
            let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
            let cp_action = params.checkpoint_action.clone().ok_or_else(|| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
                    "ERR_INVALID_CHECKPOINT_ACTION: checkpoint_manage requires checkpoint_action"
                        .into(),
                )
            })?;
            let preview = cemp_dxf::preview_dxf_checkpoint_manage(
                &safe_dxf,
                Some(workspace),
                &cemp_dxf::DxfCheckpointManagePreviewRequest {
                    checkpoint_action: cp_action,
                    doc_id: params.doc_id.clone(),
                    checkpoint_id: params.checkpoint_id.clone(),
                    label: params.label.clone(),
                    note: params.note.clone(),
                    restore_target_path: params.restore_target_path.clone(),
                    overwrite: params.overwrite.unwrap_or(false),
                    expected_source_fingerprint: None,
                    project_id: params.project_id.clone(),
                    project_revision: params
                        .project_revision
                        .as_deref()
                        .and_then(|s| s.parse::<u64>().ok()),
                },
            )
            .map_err(|e| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
                    e.to_string(),
                )
            })?;
            return Ok(serde_json::json!({
                "mode": "dxf_fallback",
                "action": "checkpoint_manage",
                "drawing_fingerprint": preview.source_fingerprint,
                "preview_token": preview.preview_token,
                "plan_sha256": preview.plan_sha256,
                "doc_id": preview.doc_id,
                "checkpoint_root_dir": preview.checkpoint_root_dir,
                "resolved_checkpoint_id": preview.resolved_checkpoint_id,
                "snapshot_sha256": preview.snapshot_sha256,
                "restore_target_path": preview.restore_target_path,
                "checkpoints": preview.checkpoints,
                "diff_summary": preview.diff_summary,
                "warnings": preview.warnings,
            }));
        }
    }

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

    if params.request.action == "named_view_manage" {
        if let Some(ref raw_dxf) = params.request.dxf_fallback_path {
            let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
            let unit_override =
                parse_dxf_units(params.request.unit_override.as_deref()).map_err(|e| {
                    AutocadWorkflowError::OperationFailed(CAP_AUTOCAD_DOCUMENT_APPLY.to_string(), e)
                })?;
            let op = build_dxf_named_view_op(&params.request)?;
            let apply_report = cemp_dxf::apply_dxf_batch(
                &safe_dxf,
                Some(workspace),
                &cemp_dxf::DxfBatchApplyRequest {
                    unit_override,
                    project_id: params.request.project_id.clone(),
                    project_revision: params
                        .request
                        .project_revision
                        .as_deref()
                        .and_then(|s| s.parse::<u64>().ok()),
                    chunk_size: None,
                    expected_source_fingerprint: params.expected_drawing_state_digest.clone(),
                    preview_token: params.preview_token.clone(),
                    approved: params.approved,
                    approval_reference: params.approval_reference.clone(),
                    output_path: None,
                    fail_on_chunk_index: None,
                    operations: vec![op],
                },
            )
            .map_err(|e| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DOCUMENT_APPLY.to_string(),
                    e.to_string(),
                )
            })?;
            let named_views =
                cemp_dxf::list_dxf_named_views(&safe_dxf, unit_override).map_err(|e| {
                    AutocadWorkflowError::OperationFailed(
                        CAP_AUTOCAD_DOCUMENT_APPLY.to_string(),
                        e.to_string(),
                    )
                })?;
            return Ok(serde_json::json!({
                "mode": "dxf_fallback",
                "action": "named_view_manage",
                "succeeded": true,
                "readback_verified": apply_report.readback_verified,
                "updated_drawing_fingerprint": apply_report.final_fingerprint.unwrap_or(apply_report.source_fingerprint),
                "named_views": named_views,
            }));
        }
    }

    if params.request.action == "checkpoint_manage" {
        if let Some(ref raw_dxf) = params.request.dxf_fallback_path {
            let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
            let cp_action = params.request.checkpoint_action.clone().ok_or_else(|| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DOCUMENT_APPLY.to_string(),
                    "ERR_INVALID_CHECKPOINT_ACTION: checkpoint_manage requires checkpoint_action"
                        .into(),
                )
            })?;
            let applied = cemp_dxf::apply_dxf_checkpoint_manage(
                &safe_dxf,
                Some(workspace),
                &cemp_dxf::DxfCheckpointManageApplyRequest {
                    checkpoint_action: cp_action,
                    doc_id: params.request.doc_id.clone(),
                    checkpoint_id: params.request.checkpoint_id.clone(),
                    label: params.request.label.clone(),
                    note: params.request.note.clone(),
                    restore_target_path: params.request.restore_target_path.clone(),
                    overwrite: params.request.overwrite.unwrap_or(false),
                    expected_source_fingerprint: params.expected_drawing_state_digest.clone(),
                    preview_token: params.preview_token.clone(),
                    approved: params.approved,
                    approval_reference: params.approval_reference.clone(),
                    project_id: params.request.project_id.clone(),
                    project_revision: params
                        .request
                        .project_revision
                        .as_deref()
                        .and_then(|s| s.parse::<u64>().ok()),
                },
            )
            .map_err(|e| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DOCUMENT_APPLY.to_string(),
                    e.to_string(),
                )
            })?;
            return Ok(serde_json::json!({
                "mode": "dxf_fallback",
                "action": "checkpoint_manage",
                "succeeded": applied.committed,
                "doc_id": applied.doc_id,
                "checkpoint_action": applied.checkpoint_action,
                "checkpoint_id": applied.checkpoint_id,
                "snapshot_file_path": applied.snapshot_file_path,
                "snapshot_sha256": applied.snapshot_sha256,
                "pre_restore_backup_checkpoint_id": applied.pre_restore_backup_checkpoint_id,
                "pre_restore_backup_sha256": applied.pre_restore_backup_sha256,
                "restored_target_path": applied.restored_target_path,
                "updated_drawing_fingerprint": applied.post_operation_fingerprint,
                "checkpoints": applied.checkpoints,
                "summary": applied.verification_summary,
            }));
        }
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
    // CAD-X2 (#44) Block BOM / Attribute Extraction filters
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_names: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_filter: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_nested_blocks: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_by_attribute_tags: Option<Vec<String>>,
    // CAD-X3 (#57) Table extraction fields
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_window_min: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_window_max: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_row_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_table_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_unit_overrides: Option<BTreeMap<String, String>>,
    // CAD-X5 (#71-#75, #77, #78) engineering measurement, takeoff & crosscheck fields
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_segment_breakdown: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner_hole_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ad_hoc_polygon: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_m_for_volume: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_1: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_2: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_a: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_b: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segment_index_a: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segment_index_b: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angular_tol_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner_void_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox_min: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox_max: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_hatches_in_area: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotation_layer_filter: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry_layer_filter: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_rel_tolerance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_abs_tolerance_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_search_radius_m: Option<f64>,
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
            block_names: None,
            layer_filter: None,
            space: None,
            include_nested_blocks: None,
            group_by_attribute_tags: None,
            table_handle: None,
            grid_window_min: None,
            grid_window_max: None,
            header_row_index: None,
            target_table_id: None,
            column_unit_overrides: None,
            include_segment_breakdown: None,
            outer_handles: None,
            inner_hole_handles: None,
            ad_hoc_polygon: None,
            thickness_m_for_volume: None,
            point_1: None,
            point_2: None,
            handle_a: None,
            handle_b: None,
            segment_index_a: None,
            segment_index_b: None,
            angular_tol_deg: None,
            outer_handle: None,
            inner_void_handles: None,
            bbox_min: None,
            bbox_max: None,
            include_hatches_in_area: None,
            annotation_layer_filter: None,
            geometry_layer_filter: None,
            area_rel_tolerance: None,
            length_abs_tolerance_m: None,
            max_search_radius_m: None,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    block_names: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer_filter: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    space: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    include_nested_blocks: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    group_by_attribute_tags: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    table_handle: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid_window_min: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid_window_max: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    header_row_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_table_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column_unit_overrides: Option<&'a BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    include_segment_breakdown: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outer_handles: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inner_hole_handles: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ad_hoc_polygon: Option<&'a Vec<[f64; 2]>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thickness_m_for_volume: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    point_1: Option<&'a Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    point_2: Option<&'a Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    handle_a: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    handle_b: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    segment_index_a: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    segment_index_b: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    angular_tol_deg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outer_handle: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inner_void_handles: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bbox_min: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bbox_max: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    include_hatches_in_area: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    annotation_layer_filter: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    geometry_layer_filter: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    area_rel_tolerance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    length_abs_tolerance_m: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_search_radius_m: Option<f64>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_empty_only: Option<bool>,
    // CAD-X3 (#62) Boundary closure & island validation inputs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_boundary_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner_island_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_filter: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_gap_search_distance: Option<f64>,
    // CAD-X6 (#79, #80, #81, #83)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_titleblock_tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titleblock_block_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_layer_regex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_bylayer_color: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_bylayer_linetype: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_bylayer_lineweight: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_text_styles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_dim_styles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_text_heights: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flag_layer_zero_geometry: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flag_defpoints_geometry: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_dimlfac: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measurement_tolerance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flag_any_text_override: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_unchanged: Option<bool>,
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
            include_empty_only: None,
            outer_boundary_handles: None,
            inner_island_handles: None,
            layer_filter: None,
            max_gap_search_distance: None,
            required_titleblock_tags: None,
            titleblock_block_pattern: None,
            allowed_layer_regex: None,
            require_bylayer_color: None,
            require_bylayer_linetype: None,
            require_bylayer_lineweight: None,
            allowed_text_styles: None,
            allowed_dim_styles: None,
            allowed_text_heights: None,
            flag_layer_zero_geometry: None,
            flag_defpoints_geometry: None,
            expected_dimlfac: None,
            measurement_tolerance: None,
            flag_any_text_override: None,
            baseline_file_path: None,
            target_file_path: None,
            include_unchanged: None,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    include_empty_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outer_boundary_handles: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inner_island_handles: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer_filter: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_gap_search_distance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    required_titleblock_tags: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    titleblock_block_pattern: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed_layer_regex: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    require_bylayer_color: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    require_bylayer_linetype: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    require_bylayer_lineweight: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed_text_styles: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed_dim_styles: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed_text_heights: Option<&'a Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    flag_layer_zero_geometry: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    flag_defpoints_geometry: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_dimlfac: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    measurement_tolerance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    flag_any_text_override: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    baseline_file_path: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_file_path: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    include_unchanged: Option<bool>,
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
    if !matches!(
        params.action.as_str(),
        "compute_intersections_and_osnaps"
            | "block_attribute_extract_bom"
            | "table_extract_to_engineering_table"
            | "measure_curves"
            | "measure_area_and_perimeter"
            | "measure_distance"
            | "measure_angle_and_curvature"
            | "measure_section_properties_2d"
            | "layer_and_entity_quantity_summary"
            | "dimension_and_text_quantity_crosscheck"
    ) {
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
            format!("Unsupported measure action '{}'", params.action),
        ));
    }

    if let Some(ref raw_dxf) = params.dxf_fallback_path {
        let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                e,
            )
        })?;

        if params.action == "table_extract_to_engineering_table" {
            let bbox = match (params.grid_window_min, params.grid_window_max) {
                (Some(mn), Some(mx)) => Some(cemp_dxf::DxfBbox2 {
                    min_x: mn[0],
                    min_y: mn[1],
                    max_x: mx[0],
                    max_y: mx[1],
                }),
                _ => None,
            };
            let report = cemp_dxf::extract_dxf_table_to_engineering_table(
                &safe_dxf,
                unit_override,
                params.table_handle.as_deref(),
                bbox,
                params.header_row_index.unwrap_or(0),
                params
                    .column_unit_overrides
                    .as_ref()
                    .unwrap_or(&BTreeMap::new()),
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

        if params.action == "block_attribute_extract_bom" {
            let report = cemp_dxf::extract_dxf_block_attributes_bom(
                &safe_dxf,
                unit_override,
                params.block_names.as_deref().unwrap_or(&[]),
                params.layer_filter.as_deref().unwrap_or(&[]),
                params.include_nested_blocks.unwrap_or(false),
                params.group_by_attribute_tags.as_deref().unwrap_or(&[]),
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

        let map_dxf_err = |e: cemp_dxf::DxfError| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                e.to_string(),
            )
        };

        if params.action == "measure_curves" {
            let report = cemp_dxf::measure_dxf_curves(
                &safe_dxf,
                unit_override,
                params.handles.as_deref().unwrap_or(&[]),
                params.include_segment_breakdown.unwrap_or(true),
            )
            .map_err(map_dxf_err)?;
            return Ok(serde_json::json!({
                "action": "measure_curves",
                "drawing_fingerprint": report.drawing_fingerprint,
                "source_units": report.source_units,
                "curve_measurements": report.entities,
                "total_length_m": report.total_length_m,
                "display_unit_totals": report.display_unit_totals,
            }));
        }

        if params.action == "measure_area_and_perimeter" {
            let report = cemp_dxf::measure_dxf_area_and_perimeter(
                &safe_dxf,
                unit_override,
                params.outer_handles.as_deref().unwrap_or(&[]),
                params.inner_hole_handles.as_deref().unwrap_or(&[]),
                params.ad_hoc_polygon.as_deref(),
                params.thickness_m_for_volume,
            )
            .map_err(map_dxf_err)?;
            return Ok(serde_json::json!({
                "action": "measure_area_and_perimeter",
                "drawing_fingerprint": report.drawing_fingerprint,
                "source_units": report.source_units,
                "area_and_perimeter": {
                    "gross_area_m2": report.gross_area_m2,
                    "holes_area_m2": report.holes_area_m2,
                    "net_area_m2": report.net_area_m2,
                    "outer_perimeter_m": report.outer_perimeter_m,
                    "total_perimeter_with_holes_m": report.total_perimeter_with_holes_m,
                    "centroid_m": report.centroid_m,
                    "computed_volume_m3": report.computed_volume_m3,
                    "per_entity_breakdown": report.per_entity_breakdown,
                }
            }));
        }

        if params.action == "measure_distance" {
            let to_pt2 = |v: Option<&Vec<f64>>,
                          name: &str|
             -> Result<Option<[f64; 2]>, AutocadWorkflowError> {
                let Some(arr) = v else { return Ok(None) };
                if arr.len() < 2 || arr.len() > 3 || arr.iter().any(|x| !x.is_finite()) {
                    return Err(AutocadWorkflowError::OperationFailed(
                        CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                        format!("{name} must have 2 or 3 finite numbers."),
                    ));
                }
                Ok(Some([arr[0], arr[1]]))
            };
            let p1 = to_pt2(params.point_1.as_ref(), "point_1")?;
            let p2 = to_pt2(params.point_2.as_ref(), "point_2")?;
            let report = cemp_dxf::measure_dxf_distance(
                &safe_dxf,
                unit_override,
                p1,
                p2,
                params.handle_a.as_deref(),
                params.handle_b.as_deref(),
            )
            .map_err(map_dxf_err)?;
            return Ok(serde_json::json!({
                "action": "measure_distance",
                "drawing_fingerprint": report.drawing_fingerprint,
                "source_units": report.source_units,
                "distance_measurement": {
                    "distance_2d_m": report.distance_2d_m,
                    "delta_x_m": report.delta_x_m,
                    "delta_y_m": report.delta_y_m,
                    "angle_in_xy_deg": report.angle_in_xy_deg,
                    "witness_point_a_m": report.witness_point_a_m,
                    "witness_point_b_m": report.witness_point_b_m,
                    "entities_intersect": report.entities_intersect,
                }
            }));
        }

        if params.action == "measure_angle_and_curvature" {
            let ha = params.handle_a.as_deref().ok_or_else(|| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                    "measure_angle_and_curvature requires handle_a.".into(),
                )
            })?;
            let report = cemp_dxf::measure_dxf_angle_and_curvature(
                &safe_dxf,
                unit_override,
                ha,
                params.segment_index_a,
                params.handle_b.as_deref(),
                params.segment_index_b,
                params.angular_tol_deg.unwrap_or(0.01),
            )
            .map_err(map_dxf_err)?;
            return Ok(serde_json::json!({
                "action": "measure_angle_and_curvature",
                "drawing_fingerprint": report.drawing_fingerprint,
                "source_units": report.source_units,
                "angle_and_curvature": {
                    "acute_angle_deg": report.acute_angle_deg,
                    "obtuse_angle_deg": report.obtuse_angle_deg,
                    "ccw_angle_deg": report.ccw_angle_deg,
                    "is_parallel": report.is_parallel,
                    "is_perpendicular": report.is_perpendicular,
                    "intersection_point_m": report.intersection_point_m,
                    "radius_m": report.radius_m,
                    "diameter_m": report.diameter_m,
                    "center_m": report.center_m,
                    "sweep_angle_deg": report.sweep_angle_deg,
                    "chord_length_m": report.chord_length_m,
                    "arc_length_m": report.arc_length_m,
                    "sagitta_m": report.sagitta_m,
                }
            }));
        }

        if params.action == "measure_section_properties_2d" {
            let oh = params.outer_handle.as_deref().ok_or_else(|| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                    "measure_section_properties_2d requires outer_handle.".into(),
                )
            })?;
            let report = cemp_dxf::measure_dxf_section_properties_2d(
                &safe_dxf,
                unit_override,
                oh,
                params.inner_void_handles.as_deref().unwrap_or(&[]),
            )
            .map_err(map_dxf_err)?;
            return Ok(serde_json::json!({
                "action": "measure_section_properties_2d",
                "drawing_fingerprint": report.drawing_fingerprint,
                "source_units": report.source_units,
                "section_properties_2d": report.properties,
            }));
        }

        if params.action == "layer_and_entity_quantity_summary" {
            let bbox = match (params.bbox_min, params.bbox_max) {
                (Some(mn), Some(mx)) => Some(cemp_dxf::DxfBbox2 {
                    min_x: mn[0],
                    min_y: mn[1],
                    max_x: mx[0],
                    max_y: mx[1],
                }),
                _ => None,
            };
            let report = cemp_dxf::summarize_dxf_layer_and_entity_quantities(
                &safe_dxf,
                unit_override,
                params.layer_filter.as_deref().unwrap_or(&[]),
                bbox,
                params.include_hatches_in_area.unwrap_or(false),
            )
            .map_err(map_dxf_err)?;
            return Ok(serde_json::json!({
                "action": "layer_and_entity_quantity_summary",
                "drawing_fingerprint": report.drawing_fingerprint,
                "source_units": report.source_units,
                "layer_quantity_summary": {
                    "include_hatches_in_area": report.include_hatches_in_area,
                    "total_entities": report.total_entities,
                    "total_open_length_m": report.total_open_length_m,
                    "total_closed_perimeter_m": report.total_closed_perimeter_m,
                    "total_closed_area_m2": report.total_closed_area_m2,
                    "total_hatch_area_m2": report.total_hatch_area_m2,
                    "effective_total_area_m2": report.effective_total_area_m2,
                    "counts_by_type": report.counts_by_type,
                    "block_counts": report.block_counts,
                    "layers": report.layers,
                },
                "engineering_table": report.engineering_table,
                "warnings": report.warnings,
            }));
        }

        if params.action == "dimension_and_text_quantity_crosscheck" {
            let report = cemp_dxf::crosscheck_dxf_annotations_and_quantities(
                &safe_dxf,
                unit_override,
                params.annotation_layer_filter.as_deref().unwrap_or(&[]),
                params.geometry_layer_filter.as_deref().unwrap_or(&[]),
                params.area_rel_tolerance.unwrap_or(0.01),
                params.length_abs_tolerance_m.unwrap_or(0.005),
                params.max_search_radius_m.unwrap_or(5.0),
            )
            .map_err(map_dxf_err)?;
            return Ok(serde_json::json!({
                "action": "dimension_and_text_quantity_crosscheck",
                "drawing_fingerprint": report.drawing_fingerprint,
                "source_units": report.source_units,
                "annotation_crosscheck": {
                    "total_checked_annotations": report.total_checked_annotations,
                    "verified_matches_count": report.verified_matches_count,
                    "skipped_non_quantity_texts_count": report.skipped_non_quantity_texts_count,
                    "verified_matches": report.verified_matches,
                    "discrepancies": report.discrepancies,
                    "unbound_annotations": report.unbound_annotations,
                    "is_clean": report.is_clean,
                }
            }));
        }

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
        block_names: params.block_names.as_ref(),
        layer_filter: params.layer_filter.as_ref(),
        space: params.space.as_deref(),
        include_nested_blocks: params.include_nested_blocks,
        group_by_attribute_tags: params.group_by_attribute_tags.as_ref(),
        table_handle: params.table_handle.as_deref(),
        grid_window_min: params.grid_window_min,
        grid_window_max: params.grid_window_max,
        header_row_index: params.header_row_index,
        target_table_id: params.target_table_id.as_deref(),
        column_unit_overrides: params.column_unit_overrides.as_ref(),
        include_segment_breakdown: params.include_segment_breakdown,
        outer_handles: params.outer_handles.as_ref(),
        inner_hole_handles: params.inner_hole_handles.as_ref(),
        ad_hoc_polygon: params.ad_hoc_polygon.as_ref(),
        thickness_m_for_volume: params.thickness_m_for_volume,
        point_1: params.point_1.as_ref(),
        point_2: params.point_2.as_ref(),
        handle_a: params.handle_a.as_deref(),
        handle_b: params.handle_b.as_deref(),
        segment_index_a: params.segment_index_a,
        segment_index_b: params.segment_index_b,
        angular_tol_deg: params.angular_tol_deg,
        outer_handle: params.outer_handle.as_deref(),
        inner_void_handles: params.inner_void_handles.as_ref(),
        bbox_min: params.bbox_min,
        bbox_max: params.bbox_max,
        include_hatches_in_area: params.include_hatches_in_area,
        annotation_layer_filter: params.annotation_layer_filter.as_ref(),
        geometry_layer_filter: params.geometry_layer_filter.as_ref(),
        area_rel_tolerance: params.area_rel_tolerance,
        length_abs_tolerance_m: params.length_abs_tolerance_m,
        max_search_radius_m: params.max_search_radius_m,
    };
    let mut val = execute_autocad_worker_json(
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
    .await?;

    if params.action == "table_extract_to_engineering_table" {
        if let Some(raw_cells_val) = val.get("raw_cells") {
            if let Ok(raw_cells) = serde_json::from_value::<Vec<Vec<String>>>(raw_cells_val.clone())
            {
                let doc_label = params
                    .target_table_id
                    .as_deref()
                    .or_else(|| val.get("document_id").and_then(|v| v.as_str()))
                    .unwrap_or("autocad");
                let empty_ov = BTreeMap::new();
                let table = cemp_dxf::build_extracted_engineering_table(
                    doc_label,
                    &raw_cells,
                    params.header_row_index.unwrap_or(0),
                    params.column_unit_overrides.as_ref().unwrap_or(&empty_ov),
                )
                .map_err(|e| {
                    AutocadWorkflowError::OperationFailed(
                        CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.to_string(),
                        e.to_string(),
                    )
                })?;
                let tval = serde_json::to_value(table)
                    .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?;
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("engineering_table".to_string(), tval);
                }
            }
        }
    }

    if params.action == "block_attribute_extract_bom" {
        if let Some(raw_rows) = val.get("aggregated_bom_rows") {
            if let Ok(bom_rows) =
                serde_json::from_value::<Vec<cemp_dxf::DxfBomGroupRow>>(raw_rows.clone())
            {
                let doc_label = val
                    .get("document_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("autocad");
                let group_tags = params.group_by_attribute_tags.as_deref().unwrap_or(&[]);
                if let Ok(table) =
                    cemp_dxf::build_bom_engineering_table(doc_label, group_tags, &bom_rows)
                {
                    if let Ok(tval) = serde_json::to_value(table) {
                        if let Some(obj) = val.as_object_mut() {
                            obj.insert("engineering_table".to_string(), tval);
                        }
                    }
                }
            }
        }
    }

    if params.action == "layer_and_entity_quantity_summary" {
        if let Some(raw_layers) = val
            .get("layer_quantity_summary")
            .and_then(|s| s.get("layers"))
        {
            if let Ok(layer_rows) =
                serde_json::from_value::<Vec<cemp_dxf::DxfLayerQuantityRow>>(raw_layers.clone())
            {
                let doc_label = val
                    .get("document_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("autocad");
                let include_hatch = val
                    .get("layer_quantity_summary")
                    .and_then(|s| s.get("include_hatches_in_area"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if let Ok(table) = cemp_dxf::build_layer_quantity_engineering_table(
                    doc_label,
                    &layer_rows,
                    include_hatch,
                ) {
                    if let Ok(tval) = serde_json::to_value(table) {
                        if let Some(obj) = val.as_object_mut() {
                            obj.insert("engineering_table".to_string(), tval);
                        }
                    }
                }
            }
        }
    }
    Ok(val)
}

pub async fn qa_and_compare_autocad_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadQaAndCompareParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if !matches!(
        params.action.as_str(),
        "topology_gaps_overlaps_and_collisions"
            | "layer_usage_and_orphan_audit"
            | "boundary_validate_closure_and_islands"
            | "drawing_preflight_and_completeness"
            | "standards_and_bylayer_audit"
            | "dimension_measurement_truth_audit"
            | "drawing_diff_revisions"
    ) {
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
            format!("Unsupported QA action '{}'", params.action),
        ));
    }

    let safe_baseline = if let Some(ref bp) = params.baseline_file_path {
        Some(
            resolve_safe_workspace_path(workspace, bp)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?,
        )
    } else {
        None
    };
    let safe_target = if let Some(ref tp) = params.target_file_path {
        Some(
            resolve_safe_workspace_path(workspace, tp)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?,
        )
    } else {
        None
    };

    if params.action == "drawing_diff_revisions" && safe_baseline.is_none() {
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
            "drawing_diff_revisions requires workspace-contained baseline_file_path.".into(),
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
        let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
            AutocadWorkflowError::OperationFailed(CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(), e)
        })?;

        if params.action == "boundary_validate_closure_and_islands" {
            let max_gap = params.max_gap_search_distance.unwrap_or(0.05);
            let default_layers: Vec<String> = params.layer.iter().cloned().collect();
            let lf = params.layer_filter.as_deref().unwrap_or(&default_layers);
            let report = cemp_dxf::validate_dxf_boundary_closure_and_islands(
                &safe_dxf,
                unit_override,
                params.outer_boundary_handles.as_deref().unwrap_or(&[]),
                params.inner_island_handles.as_deref().unwrap_or(&[]),
                lf,
                max_gap,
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

        if params.action == "layer_usage_and_orphan_audit" {
            let report = cemp_dxf::audit_dxf_layer_usage_and_orphans(
                &safe_dxf,
                unit_override,
                params.include_empty_only.unwrap_or(false),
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

        if params.action == "drawing_preflight_and_completeness" {
            let report = cemp_dxf::audit_dxf_drawing_preflight_and_completeness(
                &safe_dxf,
                unit_override,
                params.required_titleblock_tags.as_deref().unwrap_or(&[]),
                params.titleblock_block_pattern.as_deref(),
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

        if params.action == "standards_and_bylayer_audit" {
            let opts = cemp_dxf::DxfStandardsAuditOptions {
                layer_filters: params
                    .layer_filter
                    .clone()
                    .unwrap_or_else(|| params.layer.iter().cloned().collect()),
                allowed_layer_regex: params.allowed_layer_regex.clone(),
                require_bylayer_color: params.require_bylayer_color.unwrap_or(true),
                require_bylayer_linetype: params.require_bylayer_linetype.unwrap_or(true),
                require_bylayer_lineweight: params.require_bylayer_lineweight.unwrap_or(true),
                allowed_text_styles: params.allowed_text_styles.clone().unwrap_or_default(),
                allowed_dim_styles: params.allowed_dim_styles.clone().unwrap_or_default(),
                allowed_text_heights_m: params.allowed_text_heights.clone().unwrap_or_default(),
                flag_layer_zero_geometry: params.flag_layer_zero_geometry.unwrap_or(true),
                flag_defpoints_geometry: params.flag_defpoints_geometry.unwrap_or(true),
                limit: limit_i32 as usize,
            };
            let report = cemp_dxf::audit_dxf_standards_and_bylayer(&safe_dxf, unit_override, &opts)
                .map_err(|e| {
                    AutocadWorkflowError::OperationFailed(
                        CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
                        e.to_string(),
                    )
                })?;
            return serde_json::to_value(report)
                .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()));
        }

        if params.action == "dimension_measurement_truth_audit" {
            let report = cemp_dxf::audit_dxf_dimension_measurement_truth(
                &safe_dxf,
                unit_override,
                params.expected_dimlfac.unwrap_or(1.0),
                params.measurement_tolerance.unwrap_or(1e-3),
                params.flag_any_text_override.unwrap_or(true),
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

        if params.action == "drawing_diff_revisions" {
            let base_p = safe_baseline.as_deref().ok_or_else(|| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.to_string(),
                    "drawing_diff_revisions requires baseline_file_path.".into(),
                )
            })?;
            let targ_p = safe_target.as_deref().unwrap_or(&safe_dxf);
            let report = cemp_dxf::diff_dxf_drawings(
                base_p,
                unit_override,
                targ_p,
                unit_override,
                params.measurement_tolerance.unwrap_or(1e-4),
                params.include_unchanged.unwrap_or(false),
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

    let safe_baseline_str = safe_baseline
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned());
    let safe_target_str = safe_target
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned());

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
        include_empty_only: params.include_empty_only,
        outer_boundary_handles: params.outer_boundary_handles.as_ref(),
        inner_island_handles: params.inner_island_handles.as_ref(),
        layer_filter: params.layer_filter.as_ref(),
        max_gap_search_distance: params.max_gap_search_distance,
        required_titleblock_tags: params.required_titleblock_tags.as_ref(),
        titleblock_block_pattern: params.titleblock_block_pattern.as_deref(),
        allowed_layer_regex: params.allowed_layer_regex.as_deref(),
        require_bylayer_color: params.require_bylayer_color,
        require_bylayer_linetype: params.require_bylayer_linetype,
        require_bylayer_lineweight: params.require_bylayer_lineweight,
        allowed_text_styles: params.allowed_text_styles.as_ref(),
        allowed_dim_styles: params.allowed_dim_styles.as_ref(),
        allowed_text_heights: params.allowed_text_heights.as_ref(),
        flag_layer_zero_geometry: params.flag_layer_zero_geometry,
        flag_defpoints_geometry: params.flag_defpoints_geometry,
        expected_dimlfac: params.expected_dimlfac,
        measurement_tolerance: params.measurement_tolerance,
        flag_any_text_override: params.flag_any_text_override,
        baseline_file_path: safe_baseline_str.as_deref(),
        target_file_path: safe_target_str.as_deref(),
        include_unchanged: params.include_unchanged,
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

// =============================================================================
// CAD-X2 Layer & Style Governance (#08-#11, #13-#15)
// =============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadLayerStyleOpParams {
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_layers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_merged_layers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_locked_layers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub make_current: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_flags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linetypes_to_load: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_lin_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_file_or_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_factor: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oblique_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_style_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overall_scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linear_scale_factor: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimal_places: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recompute_referencing_dimensions: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadLayerStylePreviewParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    pub operations: Vec<AutocadLayerStyleOpParams>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadLayerStyleApplyParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    pub document_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    pub expected_drawing_state_digest: String,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    pub operations: Vec<AutocadLayerStyleOpParams>,
}

fn contain_layer_style_ops(
    workspace: &Path,
    ops: &[AutocadLayerStyleOpParams],
) -> Result<Vec<AutocadLayerStyleOpParams>, AutocadWorkflowError> {
    let mut out = Vec::with_capacity(ops.len());
    for op in ops {
        let mut cloned = op.clone();
        if let Some(ref lin) = op.source_lin_file {
            if lin.contains('\\') || lin.contains('/') || lin.contains("..") {
                let safe = resolve_safe_workspace_path(workspace, lin)
                    .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
                cloned.source_lin_file = Some(safe.to_string_lossy().into_owned());
            }
        }
        out.push(cloned);
    }
    Ok(out)
}

pub async fn preview_autocad_layer_style_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadLayerStylePreviewParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    let mut contained = params.clone();
    contained.operations = contain_layer_style_ops(workspace, &params.operations)?;
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_LAYER_STYLE_PREVIEW,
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

pub async fn apply_autocad_layer_style_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadLayerStyleApplyParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if !params.approved {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approved=true is required for cemp_autocad_layer_style_apply".into(),
        ));
    }
    if params.approval_reference.trim().is_empty() {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approval_reference cannot be empty".into(),
        ));
    }
    let mut contained = params.clone();
    contained.operations = contain_layer_style_ops(workspace, &params.operations)?;
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_LAYER_STYLE_APPLY,
        PermissionContext {
            granted_scope: PermissionScope::MutationApply,
            approved: true,
            approval_reference: Some(params.approval_reference.clone()),
        },
        60_000,
        &contained,
    )
    .await
}

// =============================================================================
// CAD-X2 Block, Attribute & XREF Governance (#41-#43, #45-#47)
// =============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadAttdefSpecParams {
    pub tag: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub default_value: String,
    #[serde(default)]
    pub position: Option<Vec<f64>>,
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_constant: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_preset: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadBlockAttributeUpdateParams {
    pub handle: String,
    pub attributes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadDynamicBlockPropertyUpdateParams {
    pub handle: String,
    pub property_name: String,
    pub value: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_unit_type: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadBlockXrefOpParams {
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_point: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_entities: Option<Vec<AutocadEditOpParams>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribute_definitions: Option<Vec<AutocadAttdefSpecParams>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_entity_disposition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite_existing: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_block_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_block_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_insert_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purge_old_block_if_unreferenced: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates: Option<Vec<AutocadBlockAttributeUpdateParams>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attsync_block_names: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fail_on_missing_tag: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xref_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xref_file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insertion_point: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_relative_path: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xref_names: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_paths: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_property_updates: Option<Vec<AutocadDynamicBlockPropertyUpdateParams>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadBlockXrefPreviewParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    pub operations: Vec<AutocadBlockXrefOpParams>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadBlockXrefApplyParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    pub document_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    pub expected_drawing_state_digest: String,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    pub operations: Vec<AutocadBlockXrefOpParams>,
}

fn contain_block_xref_ops(
    workspace: &Path,
    ops: &[AutocadBlockXrefOpParams],
) -> Result<Vec<AutocadBlockXrefOpParams>, AutocadWorkflowError> {
    let mut out = Vec::with_capacity(ops.len());
    for op in ops {
        let mut cloned = op.clone();
        if op.op == "set_dynamic_block_property" {
            let updates = op.dynamic_property_updates.as_ref().ok_or_else(|| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_BLOCK_XREF_PREVIEW.to_string(),
                    "ERR_INVALID_BLOCK_OP: set_dynamic_block_property requires non-empty dynamic_property_updates".into(),
                )
            })?;
            if updates.is_empty() {
                return Err(AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_BLOCK_XREF_PREVIEW.to_string(),
                    "ERR_INVALID_BLOCK_OP: dynamic_property_updates cannot be empty".into(),
                ));
            }
            for u in updates {
                if u.handle.trim().is_empty() || u.property_name.trim().is_empty() {
                    return Err(AutocadWorkflowError::OperationFailed(
                        CAP_AUTOCAD_BLOCK_XREF_PREVIEW.to_string(),
                        "ERR_INVALID_BLOCK_OP: dynamic property update requires non-empty handle and property_name".into(),
                    ));
                }
                match &u.value {
                    serde_json::Value::Number(n) => {
                        if n.as_f64().is_none_or(|v| !v.is_finite()) {
                            return Err(AutocadWorkflowError::OperationFailed(
                                CAP_AUTOCAD_BLOCK_XREF_PREVIEW.to_string(),
                                "ERR_NON_FINITE_PROPERTY_VALUE: numeric dynamic property value must be finite".into(),
                            ));
                        }
                    }
                    serde_json::Value::String(_) => {}
                    _ => {
                        return Err(AutocadWorkflowError::OperationFailed(
                            CAP_AUTOCAD_BLOCK_XREF_PREVIEW.to_string(),
                            "ERR_DYNAMIC_PROPERTY_TYPE_MISMATCH: dynamic property value must be numeric or string".into(),
                        ));
                    }
                }
            }
        }
        if let Some(ref p) = op.target_file_path {
            let safe = resolve_safe_workspace_path(workspace, p)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
            cloned.target_file_path = Some(safe.to_string_lossy().into_owned());
        }
        if let Some(ref p) = op.xref_file_path {
            let safe = resolve_safe_workspace_path(workspace, p)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
            cloned.xref_file_path = Some(safe.to_string_lossy().into_owned());
        }
        if let Some(ref map) = op.new_paths {
            let mut safe_map = BTreeMap::new();
            for (k, v) in map {
                let safe = resolve_safe_workspace_path(workspace, v)
                    .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
                safe_map.insert(k.clone(), safe.to_string_lossy().into_owned());
            }
            cloned.new_paths = Some(safe_map);
        }
        out.push(cloned);
    }
    Ok(out)
}

pub async fn preview_autocad_block_xref_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadBlockXrefPreviewParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    let mut contained = params.clone();
    contained.operations = contain_block_xref_ops(workspace, &params.operations)?;
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_BLOCK_XREF_PREVIEW,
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

pub async fn apply_autocad_block_xref_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadBlockXrefApplyParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if !params.approved {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approved=true is required for cemp_autocad_block_xref_apply".into(),
        ));
    }
    if params.approval_reference.trim().is_empty() {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approval_reference cannot be empty".into(),
        ));
    }
    let mut contained = params.clone();
    contained.operations = contain_block_xref_ops(workspace, &params.operations)?;
    let value = execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_BLOCK_XREF_APPLY,
        PermissionContext {
            granted_scope: PermissionScope::MutationApply,
            approved: true,
            approval_reference: Some(params.approval_reference.clone()),
        },
        60_000,
        &contained,
    )
    .await?;

    if workspace.join("manifest.json").is_file() {
        if let Some(paths) = value.get("exported_paths").and_then(|v| v.as_array()) {
            for item in paths {
                if let Some(out_path) = item.as_str() {
                    let p = Path::new(out_path);
                    if let Ok(rel) = p.strip_prefix(workspace) {
                        let art_type = if out_path.to_ascii_lowercase().ends_with(".dxf") {
                            ArtifactType::DrawingDxf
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
        }
    }

    Ok(value)
}

// =============================================================================
// CAD-X3 Selection, Filter & Text Search (#16-#21, #48)
// =============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadSelectAndFilterParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    /// Optional workspace-contained DXF path for headless fallback selection without live AutoCAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxf_fallback_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_drawing_fingerprint: Option<String>,
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_pt: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_pt: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polygon_vertices: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_fence: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_glob: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_filter: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude_locked_layers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_index: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_color_bylayer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linetype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_linetype_bylayer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineweight: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_lineweight_bylayer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_any_bylayer_override: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_closed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_regex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_text_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_text_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimension_subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_dimension_measurement: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_dimension_measurement: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_dimension_overridden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_name_glob: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribute_predicates: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_regex: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole_word: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scopes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spaces: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

#[derive(Serialize)]
struct AutocadSelectAndFilterWorkerRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    instance_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_id: Option<&'a str>,
    mode: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_pt: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_pt: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    polygon_vertices: Option<&'a Vec<[f64; 2]>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_fence: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer_glob: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer_filter: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    entity_types: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    exclude_locked_layers: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color_index: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_color_bylayer: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    linetype: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_linetype_bylayer: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lineweight: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_lineweight_bylayer: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    has_any_bylayer_override: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_closed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_regex: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_style: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_text_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_text_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dimension_subtype: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_dimension_measurement: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_dimension_measurement: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_dimension_overridden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    block_name_glob: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attribute_predicates: Option<&'a BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    space: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pattern: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_regex: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    case_sensitive: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    whole_word: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scopes: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spaces: Option<&'a Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<usize>,
}

pub async fn select_and_filter_autocad_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadSelectAndFilterParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if !matches!(
        params.mode.as_str(),
        "window"
            | "crossing_window"
            | "window_polygon"
            | "crossing_polygon"
            | "by_visual_properties"
            | "by_annotation_predicates"
            | "text_find"
    ) {
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_SELECT_AND_FILTER.to_string(),
            format!("Unsupported selection mode '{}'", params.mode),
        ));
    }

    if let Some(ref raw_dxf) = params.dxf_fallback_path {
        let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
            AutocadWorkflowError::OperationFailed(CAP_AUTOCAD_SELECT_AND_FILTER.to_string(), e)
        })?;
        let req = cemp_dxf::DxfSelectAndFilterRequest {
            unit_override,
            expected_drawing_fingerprint: params.expected_drawing_fingerprint.clone(),
            mode: params.mode.clone(),
            filter: cemp_dxf::DxfSelectionFilter {
                mode: Some(params.mode.clone()),
                min_pt: params.min_pt,
                max_pt: params.max_pt,
                polygon_vertices: params.polygon_vertices.clone(),
                is_fence: params.is_fence,
                layer_glob: params.layer_glob.clone(),
                layer_filter: params.layer_filter.clone(),
                entity_types: params.entity_types.clone(),
                exclude_locked_layers: params.exclude_locked_layers,
                color_index: params.color_index,
                is_color_bylayer: params.is_color_bylayer,
                linetype: params.linetype.clone(),
                is_linetype_bylayer: params.is_linetype_bylayer,
                lineweight: params.lineweight,
                is_lineweight_bylayer: params.is_lineweight_bylayer,
                has_any_bylayer_override: params.has_any_bylayer_override,
                is_closed: params.is_closed,
                visible: params.visible,
                text_regex: params.text_regex.clone(),
                text_style: params.text_style.clone(),
                min_text_height: params.min_text_height,
                max_text_height: params.max_text_height,
                dimension_subtype: params.dimension_subtype.clone(),
                min_dimension_measurement: params.min_dimension_measurement,
                max_dimension_measurement: params.max_dimension_measurement,
                is_dimension_overridden: params.is_dimension_overridden,
                block_name_glob: params.block_name_glob.clone(),
                attribute_predicates: params.attribute_predicates.clone(),
                space: params.space.clone(),
            },
            pattern: params.pattern.clone(),
            is_regex: params.is_regex,
            case_sensitive: params.case_sensitive,
            whole_word: params.whole_word,
            scopes: params.scopes.clone(),
            spaces: params.spaces.clone(),
            offset: params.offset,
            limit: params.limit,
        };
        let report = cemp_dxf::select_and_filter_dxf_entities(&safe_dxf, &req).map_err(|e| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_SELECT_AND_FILTER.to_string(),
                e.to_string(),
            )
        })?;
        return serde_json::to_value(report)
            .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()));
    }

    let worker_payload = AutocadSelectAndFilterWorkerRequest {
        instance_id: params.instance_id.as_deref(),
        document_id: params.document_id.as_deref(),
        mode: &params.mode,
        min_pt: params.min_pt,
        max_pt: params.max_pt,
        polygon_vertices: params.polygon_vertices.as_ref(),
        is_fence: params.is_fence,
        layer_glob: params.layer_glob.as_deref(),
        layer_filter: params.layer_filter.as_ref(),
        entity_types: params.entity_types.as_ref(),
        exclude_locked_layers: params.exclude_locked_layers,
        color_index: params.color_index,
        is_color_bylayer: params.is_color_bylayer,
        linetype: params.linetype.as_deref(),
        is_linetype_bylayer: params.is_linetype_bylayer,
        lineweight: params.lineweight,
        is_lineweight_bylayer: params.is_lineweight_bylayer,
        has_any_bylayer_override: params.has_any_bylayer_override,
        is_closed: params.is_closed,
        visible: params.visible,
        text_regex: params.text_regex.as_deref(),
        text_style: params.text_style.as_deref(),
        min_text_height: params.min_text_height,
        max_text_height: params.max_text_height,
        dimension_subtype: params.dimension_subtype.as_deref(),
        min_dimension_measurement: params.min_dimension_measurement,
        max_dimension_measurement: params.max_dimension_measurement,
        is_dimension_overridden: params.is_dimension_overridden,
        block_name_glob: params.block_name_glob.as_deref(),
        attribute_predicates: params.attribute_predicates.as_ref(),
        space: params.space.as_deref(),
        pattern: params.pattern.as_deref(),
        is_regex: params.is_regex,
        case_sensitive: params.case_sensitive,
        whole_word: params.whole_word,
        scopes: params.scopes.as_ref(),
        spaces: params.spaces.as_ref(),
        offset: params.offset,
        limit: params.limit,
    };
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_SELECT_AND_FILTER,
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

// =============================================================================
// CAD-X4 (#64-#70) Named View DXF Helper & Layout/Viewport/Plot Workflows
// =============================================================================

fn build_dxf_named_view_op(
    params: &AutocadDocumentLifecycleParams,
) -> Result<cemp_dxf::DxfMutationOp, AutocadWorkflowError> {
    let view_action = params.view_action.clone().ok_or_else(|| {
        AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
            "ERR_INVALID_VIEW_ACTION: named_view_manage requires view_action".into(),
        )
    })?;
    let (view_center_m, view_width_m, view_height_m) = if let Some(ref bb) = params.view_bbox {
        if bb.len() != 4 || bb[2] <= bb[0] || bb[3] <= bb[1] {
            return Err(AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
                "ERR_INVALID_BBOX: view_bbox must have [min_x, min_y, max_x, max_y] with max > min"
                    .into(),
            ));
        }
        (
            Some([0.5 * (bb[0] + bb[2]), 0.5 * (bb[1] + bb[3])]),
            Some(bb[2] - bb[0]),
            Some(bb[3] - bb[1]),
        )
    } else if let Some(ref vc) = params.view_center {
        if vc.len() != 2 {
            return Err(AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DOCUMENT_PREVIEW.to_string(),
                "ERR_INVALID_POINT: view_center must have length 2".into(),
            ));
        }
        (Some([vc[0], vc[1]]), params.view_width, params.view_height)
    } else {
        (None, params.view_width, params.view_height)
    };
    Ok(cemp_dxf::DxfMutationOp::NamedViewManage {
        view_action,
        view_name: params.view_name.clone(),
        view_center_m,
        view_width_m,
        view_height_m,
        associated_layer_state: params.associated_layer_state.clone(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadLayoutViewportOpParams {
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_layout_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activate_after: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_order: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot_device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_media_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stylesheet_ctb_or_stb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot_window_mm: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_to_fit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center_plot: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_center_mm: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_width_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_height_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_view_center: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_scale_ratio: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub twist_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen_layers_in_viewport: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze_layers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thaw_layers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspect_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_names: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_directory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_into_single_pdf_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stylesheet_ctb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadLayoutViewportPreviewParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxf_fallback_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    pub operations: Vec<AutocadLayoutViewportOpParams>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadLayoutViewportApplyParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxf_fallback_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_drawing_fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_drawing_state_digest: Option<String>,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    pub operations: Vec<AutocadLayoutViewportOpParams>,
}

#[derive(Serialize)]
struct AutocadLayoutViewportWorkerPreviewRequest<'a> {
    instance_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_revision: Option<&'a str>,
    operations: &'a [AutocadLayoutViewportOpParams],
}

#[derive(Serialize)]
struct AutocadLayoutViewportWorkerApplyRequest<'a> {
    instance_id: &'a str,
    document_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_revision: Option<&'a str>,
    expected_drawing_state_digest: &'a str,
    preview_token: &'a str,
    approved: bool,
    approval_reference: &'a str,
    operations: &'a [AutocadLayoutViewportOpParams],
}

fn contain_layout_viewport_ops(
    workspace: &Path,
    ops: &[AutocadLayoutViewportOpParams],
) -> Result<Vec<AutocadLayoutViewportOpParams>, AutocadWorkflowError> {
    let mut out = Vec::with_capacity(ops.len());
    for op in ops {
        let mut c = op.clone();
        if c.op == "batch_plot_multi_layout_pdf" {
            let raw_dir = c.output_directory.as_deref().ok_or_else(|| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW.to_string(),
                    "ERR_MISSING_OUTPUT_DIR: batch_plot_multi_layout_pdf requires output_directory"
                        .into(),
                )
            })?;
            let safe_dir = resolve_safe_workspace_path(workspace, raw_dir)
                .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
            c.output_directory = Some(safe_dir.to_string_lossy().into_owned());
            if let Some(ref raw_merge) = c.merge_into_single_pdf_path {
                let safe_merge = resolve_safe_workspace_path(workspace, raw_merge)
                    .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
                c.merge_into_single_pdf_path = Some(safe_merge.to_string_lossy().into_owned());
            }
        }
        out.push(c);
    }
    Ok(out)
}

fn layout_viewport_op_to_dxf(
    op: &AutocadLayoutViewportOpParams,
) -> Result<cemp_dxf::DxfMutationOp, AutocadWorkflowError> {
    let err = |msg: String| {
        AutocadWorkflowError::OperationFailed(CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW.to_string(), msg)
    };
    let pt2 = |opt: &Option<Vec<f64>>, name: &str| -> Result<[f64; 2], AutocadWorkflowError> {
        let v = opt
            .as_ref()
            .ok_or_else(|| err(format!("Missing required [x, y] field '{name}'")))?;
        if v.len() != 2 {
            return Err(err(format!("Field '{name}' must have length 2")));
        }
        Ok([v[0], v[1]])
    };
    match op.op.as_str() {
        "layout_lifecycle" => Ok(cemp_dxf::DxfMutationOp::LayoutLifecycle {
            sub_action: op.sub_action.clone().unwrap_or_default(),
            layout_name: op.layout_name.clone().unwrap_or_default(),
            target_layout_name: op.target_layout_name.clone(),
            activate_after: op.activate_after,
        }),
        "layout_reorder_and_page_setup" => {
            let win = op
                .plot_window_mm
                .as_ref()
                .map(|v| {
                    if v.len() != 4 {
                        Err(err("plot_window_mm must have length 4".into()))
                    } else {
                        Ok([v[0], v[1], v[2], v[3]])
                    }
                })
                .transpose()?;
            Ok(cemp_dxf::DxfMutationOp::LayoutReorderAndPageSetup {
                layout_name: op.layout_name.clone().unwrap_or_default(),
                tab_order: op.tab_order,
                plot_device: op.plot_device.clone(),
                canonical_media_name: op.canonical_media_name.clone(),
                stylesheet_ctb_or_stb: op.stylesheet_ctb_or_stb.clone(),
                orientation: op.orientation.clone(),
                plot_type: op.plot_type.clone(),
                plot_window_mm: win,
                scale_to_fit: op.scale_to_fit,
                center_plot: op.center_plot,
            })
        }
        "viewport_create" => Ok(cemp_dxf::DxfMutationOp::ViewportCreate {
            layout_name: op.layout_name.clone().unwrap_or_default(),
            paper_center_mm: pt2(&op.paper_center_mm, "paper_center_mm")?,
            paper_width_mm: op
                .paper_width_mm
                .ok_or_else(|| err("Missing paper_width_mm".into()))?,
            paper_height_mm: op
                .paper_height_mm
                .ok_or_else(|| err("Missing paper_height_mm".into()))?,
            model_view_center_m: pt2(&op.model_view_center, "model_view_center")?,
            standard_scale_ratio: op.standard_scale_ratio.clone(),
            custom_scale: op.custom_scale,
            twist_angle_deg: op.twist_angle_deg,
            locked: op.locked,
            frozen_layers_in_viewport: op.frozen_layers_in_viewport.clone(),
            layer: op.layer.clone(),
        }),
        "viewport_inspect_scale_lock" => Ok(cemp_dxf::DxfMutationOp::ViewportInspectScaleLock {
            layout_name: op.layout_name.clone(),
            viewport_handle: op.viewport_handle.clone(),
            inspect_only: op.inspect_only,
            standard_scale_ratio: op.standard_scale_ratio.clone(),
            custom_scale: op.custom_scale,
            model_view_center_m: op
                .model_view_center
                .as_ref()
                .map(|v| {
                    if v.len() != 2 {
                        Err(err("model_view_center must have length 2".into()))
                    } else {
                        Ok([v[0], v[1]])
                    }
                })
                .transpose()?,
            twist_angle_deg: op.twist_angle_deg,
            locked: op.locked,
            freeze_layers: op.freeze_layers.clone(),
            thaw_layers: op.thaw_layers.clone(),
        }),
        "change_space" => Ok(cemp_dxf::DxfMutationOp::ChangeSpace {
            source_handles: op.source_handles.clone().unwrap_or_default(),
            direction: op.direction.clone().unwrap_or_default(),
            layout_name: op.layout_name.clone().unwrap_or_default(),
            viewport_handle: op.viewport_handle.clone().unwrap_or_default(),
        }),
        "batch_plot_multi_layout_pdf" => Ok(cemp_dxf::DxfMutationOp::BatchPlotMultiLayoutPdf {
            layout_names: op.layout_names.clone(),
            output_directory: op.output_directory.clone().unwrap_or_default(),
            filename_pattern: op.filename_pattern.clone(),
            merge_into_single_pdf_path: op.merge_into_single_pdf_path.clone(),
            stylesheet_ctb: op.stylesheet_ctb.clone(),
            overwrite: op.overwrite,
        }),
        other => Err(err(format!("Unsupported layout/viewport op '{other}'"))),
    }
}

pub async fn preview_autocad_layout_viewport_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadLayoutViewportPreviewParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    let contained_ops = contain_layout_viewport_ops(workspace, &params.operations)?;

    if let Some(ref raw_dxf) = params.dxf_fallback_path {
        let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW.to_string(),
                e,
            )
        })?;
        let dxf_ops = contained_ops
            .iter()
            .map(layout_viewport_op_to_dxf)
            .collect::<Result<Vec<_>, _>>()?;
        let preview = cemp_dxf::preview_dxf_batch(
            &safe_dxf,
            &cemp_dxf::DxfBatchPreviewRequest {
                unit_override,
                project_id: params.project_id.clone(),
                project_revision: params
                    .project_revision
                    .as_deref()
                    .and_then(|s| s.parse::<u64>().ok()),
                chunk_size: None,
                operations: dxf_ops,
            },
        )
        .map_err(|e| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW.to_string(),
                e.to_string(),
            )
        })?;
        let layouts_snap = cemp_dxf::list_dxf_layouts(&safe_dxf).ok();
        let viewports_snap = cemp_dxf::list_dxf_viewports(&safe_dxf, None).ok();
        return Ok(serde_json::json!({
            "mode": "dxf_fallback",
            "drawing_fingerprint": preview.source_fingerprint,
            "preview_token": preview.preview_token,
            "plan_sha256": preview.plan_sha256,
            "planned_operations": preview.total_operations,
            "diff_summary": preview.diff_summary,
            "layouts_snapshot": layouts_snap,
            "viewports_snapshot": viewports_snap,
        }));
    }

    let instance_id = params.instance_id.as_deref().ok_or_else(|| {
        AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW.to_string(),
            "instance_id is required when dxf_fallback_path is not supplied".into(),
        )
    })?;
    let worker_req = AutocadLayoutViewportWorkerPreviewRequest {
        instance_id,
        document_id: params.document_id.as_deref(),
        project_id: params.project_id.as_deref(),
        project_revision: params.project_revision.as_deref(),
        operations: &contained_ops,
    };
    execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW,
        PermissionContext {
            granted_scope: PermissionScope::MutationPreview,
            approved: false,
            approval_reference: None,
        },
        30_000,
        &worker_req,
    )
    .await
}

pub async fn apply_autocad_layout_viewport_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadLayoutViewportApplyParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if !params.approved {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approved=true is required for cemp_autocad_layout_viewport_apply".into(),
        ));
    }
    if params.approval_reference.trim().is_empty() {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approval_reference cannot be empty".into(),
        ));
    }

    let contained_ops = contain_layout_viewport_ops(workspace, &params.operations)?;

    if let Some(ref raw_dxf) = params.dxf_fallback_path {
        let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
            AutocadWorkflowError::OperationFailed(CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY.to_string(), e)
        })?;
        let dxf_ops = contained_ops
            .iter()
            .map(layout_viewport_op_to_dxf)
            .collect::<Result<Vec<_>, _>>()?;
        let expected_fp = params
            .expected_drawing_fingerprint
            .clone()
            .or_else(|| params.expected_drawing_state_digest.clone())
            .ok_or_else(|| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY.to_string(),
                    "expected_drawing_fingerprint or expected_drawing_state_digest is required"
                        .into(),
                )
            })?;
        let report = cemp_dxf::apply_dxf_batch(
            &safe_dxf,
            Some(workspace),
            &cemp_dxf::DxfBatchApplyRequest {
                unit_override,
                project_id: params.project_id.clone(),
                project_revision: params
                    .project_revision
                    .as_deref()
                    .and_then(|s| s.parse::<u64>().ok()),
                chunk_size: None,
                expected_source_fingerprint: expected_fp,
                preview_token: params.preview_token.clone(),
                approved: params.approved,
                approval_reference: params.approval_reference.clone(),
                output_path: None,
                fail_on_chunk_index: None,
                operations: dxf_ops,
            },
        )
        .map_err(|e| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY.to_string(),
                e.to_string(),
            )
        })?;
        let layouts_after = cemp_dxf::list_dxf_layouts(&safe_dxf).ok();
        let viewports = cemp_dxf::list_dxf_viewports(&safe_dxf, None).ok();
        if workspace.join("manifest.json").is_file() {
            if let Ok(rel) = safe_dxf.strip_prefix(workspace) {
                let _ = ArtifactManifest::register_artifact_with_lock(
                    workspace,
                    &rel.to_string_lossy(),
                    ArtifactType::DrawingDxf,
                );
            }
        }
        return Ok(serde_json::json!({
            "mode": "dxf_fallback",
            "readback_verified": report.readback_verified,
            "updated_drawing_fingerprint": report.final_fingerprint.unwrap_or(report.source_fingerprint),
            "created_handles": report.created_handles,
            "erased_handles": report.erased_handles,
            "layouts_after": layouts_after,
            "viewports": viewports,
        }));
    }

    let instance_id = params.instance_id.as_deref().ok_or_else(|| {
        AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY.to_string(),
            "instance_id is required".into(),
        )
    })?;
    let document_id = params.document_id.as_deref().ok_or_else(|| {
        AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY.to_string(),
            "document_id is required".into(),
        )
    })?;
    let expected_digest = params
        .expected_drawing_state_digest
        .as_deref()
        .ok_or_else(|| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY.to_string(),
                "expected_drawing_state_digest is required".into(),
            )
        })?;

    let worker_req = AutocadLayoutViewportWorkerApplyRequest {
        instance_id,
        document_id,
        project_id: params.project_id.as_deref(),
        project_revision: params.project_revision.as_deref(),
        expected_drawing_state_digest: expected_digest,
        preview_token: &params.preview_token,
        approved: params.approved,
        approval_reference: &params.approval_reference,
        operations: &contained_ops,
    };
    let value = execute_autocad_worker_json(
        workspace,
        Some(slot),
        CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY,
        PermissionContext {
            granted_scope: PermissionScope::MutationApply,
            approved: true,
            approval_reference: Some(params.approval_reference.clone()),
        },
        120_000,
        &worker_req,
    )
    .await?;

    if workspace.join("manifest.json").is_file() {
        if let Some(sheets) = value.get("plotted_sheets").and_then(|v| v.as_array()) {
            for sheet in sheets {
                if let Some(p_str) = sheet.get("pdf_path").and_then(|v| v.as_str()) {
                    if let Ok(rel) = Path::new(p_str).strip_prefix(workspace) {
                        let _ = ArtifactManifest::register_artifact_with_lock(
                            workspace,
                            &rel.to_string_lossy(),
                            ArtifactType::ReportPdf,
                        );
                    }
                }
            }
        }
        if let Some(p_str) = value
            .get("merged_pdf")
            .and_then(|v| v.get("pdf_path"))
            .and_then(|v| v.as_str())
        {
            if let Ok(rel) = Path::new(p_str).strip_prefix(workspace) {
                let _ = ArtifactManifest::register_artifact_with_lock(
                    workspace,
                    &rel.to_string_lossy(),
                    ArtifactType::ReportPdf,
                );
            }
        }
    }

    Ok(value)
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadCivil2dWorkflowPreviewParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxf_fallback_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk_size: Option<i32>,
    pub request: cemp_dxf::Civil2dWorkflowRequest,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadCivil2dWorkflowApplyParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxf_fallback_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk_size: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_drawing_state_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_source_fingerprint: Option<String>,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    pub request: cemp_dxf::Civil2dWorkflowRequest,
}

pub fn dxf_op_to_autocad_edit_op(
    op: &cemp_dxf::DxfMutationOp,
) -> Result<AutocadEditOpParams, AutocadWorkflowError> {
    use cemp_dxf::{DxfDimensionSubtype, DxfMutationOp};
    Ok(match op {
        DxfMutationOp::CreateLayer {
            name,
            color_index,
            linetype,
            lineweight,
            is_frozen,
            is_locked,
            is_on,
        } => AutocadEditOpParams {
            op: "create_layer".into(),
            name: Some(name.clone()),
            color_index: *color_index,
            linetype: linetype.clone(),
            lineweight: lineweight.map(i32::from),
            is_frozen: Some(*is_frozen),
            is_locked: Some(*is_locked),
            is_off: Some(!*is_on),
            ..Default::default()
        },
        DxfMutationOp::CreateLine {
            start_m,
            end_m,
            layer,
            color_index,
        } => AutocadEditOpParams {
            op: "create_line".into(),
            start: Some(start_m.to_vec()),
            end: Some(end_m.to_vec()),
            layer: Some(layer.clone()),
            color_index: *color_index,
            ..Default::default()
        },
        DxfMutationOp::CreateCircle {
            center_m,
            radius_m,
            layer,
            color_index,
        } => AutocadEditOpParams {
            op: "create_circle".into(),
            center: Some(center_m.to_vec()),
            radius: Some(*radius_m),
            layer: Some(layer.clone()),
            color_index: *color_index,
            ..Default::default()
        },
        DxfMutationOp::CreateLwPolyline {
            vertices,
            is_closed,
            layer,
            elevation_m: _,
            color_index,
        } => AutocadEditOpParams {
            op: "create_lwpolyline".into(),
            vertices: Some(
                vertices
                    .iter()
                    .map(|v| AutocadEditPolylineVertexParams {
                        x: v.x_m,
                        y: v.y_m,
                        bulge: Some(v.bulge),
                    })
                    .collect(),
            ),
            is_closed: Some(*is_closed),
            layer: Some(layer.clone()),
            color_index: *color_index,
            ..Default::default()
        },
        DxfMutationOp::InsertBlock {
            block_name,
            insertion_point_m,
            scale,
            rotation_deg,
            layer,
            attributes,
        } => AutocadEditOpParams {
            op: "insert_block".into(),
            block_name: Some(block_name.clone()),
            insertion_point: Some(insertion_point_m.to_vec()),
            scale: Some(scale.to_vec()),
            rotation_deg: Some(*rotation_deg),
            layer: Some(layer.clone()),
            attributes: if attributes.is_empty() {
                None
            } else {
                Some(attributes.clone())
            },
            ..Default::default()
        },
        DxfMutationOp::CreateText {
            value,
            location_m,
            height_m,
            rotation_deg,
            layer,
            style: _,
            color_index,
        } => AutocadEditOpParams {
            op: "create_text".into(),
            text_value: Some(value.clone()),
            insertion_point: Some(location_m.to_vec()),
            text_height: Some(*height_m),
            rotation_deg: Some(*rotation_deg),
            layer: Some(layer.clone()),
            color_index: *color_index,
            ..Default::default()
        },
        DxfMutationOp::CreateDimension {
            subtype,
            point1_m,
            point2_m,
            text_mid_point_m,
            layer,
            dim_style: _,
            override_text,
        } => AutocadEditOpParams {
            op: "create_dimension".into(),
            dimension_subtype: Some(match subtype {
                DxfDimensionSubtype::LinearOrAligned => "linear_or_aligned".into(),
                DxfDimensionSubtype::Radial => "radial".into(),
                DxfDimensionSubtype::Diameter => "diameter".into(),
                DxfDimensionSubtype::Angular3Point => "angular_3point".into(),
                DxfDimensionSubtype::Ordinate => "ordinate".into(),
            }),
            start: Some(point1_m.to_vec()),
            end: Some(point2_m.to_vec()),
            center: Some(text_mid_point_m.to_vec()),
            layer: Some(layer.clone()),
            text_value: override_text.clone(),
            ..Default::default()
        },
        DxfMutationOp::CreateDonutOrSolid2d {
            sub_kind,
            center_m,
            inner_diameter_m,
            outer_diameter_m,
            corners_m,
            layer,
            color_index,
        } => AutocadEditOpParams {
            op: "create_donut_or_solid2d".into(),
            sub_kind: Some(sub_kind.clone()),
            center: center_m.map(|p| p.to_vec()),
            inner_diameter: *inner_diameter_m,
            outer_diameter: *outer_diameter_m,
            corners: corners_m
                .as_ref()
                .map(|cs| cs.iter().map(|c| c.to_vec()).collect()),
            layer: Some(layer.clone()),
            color_index: *color_index,
            ..Default::default()
        },
        DxfMutationOp::CreateTable {
            insertion_point_m,
            title,
            headers,
            table_rows,
            column_widths_m,
            row_height_m,
            text_height_m,
            table_style,
            merged_ranges,
            layer,
            color_index,
        } => AutocadEditOpParams {
            op: "create_table".into(),
            insertion_point: Some(insertion_point_m.to_vec()),
            title: title.clone(),
            headers: Some(headers.clone()),
            table_rows: Some(table_rows.clone()),
            column_widths: Some(column_widths_m.clone()),
            row_height: Some(*row_height_m),
            text_height: Some(*text_height_m),
            table_style: table_style.clone(),
            merged_ranges: merged_ranges.clone(),
            layer: Some(layer.clone()),
            color_index: *color_index,
            ..Default::default()
        },
        other => {
            return Err(AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.to_string(),
                format!("Unsupported compiled Civil2D AutoCAD op: {other:?}"),
            ));
        }
    })
}

pub async fn preview_autocad_civil2d_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadCivil2dWorkflowPreviewParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if let Some(ref raw_dxf) = params.dxf_fallback_path {
        let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
            AutocadWorkflowError::OperationFailed(CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.to_string(), e)
        })?;
        let project_revision = params
            .project_revision
            .as_deref()
            .and_then(|s| s.parse::<u64>().ok());
        let resp = cemp_dxf::preview_dxf_civil2d(
            &safe_dxf,
            &cemp_dxf::DxfCivil2dPreviewRequest {
                unit_override,
                project_id: params.project_id.clone(),
                project_revision,
                chunk_size: params.chunk_size.map(|c| c.max(1) as usize),
                request: params.request.clone(),
            },
        )
        .map_err(|e| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.to_string(),
                e.to_string(),
            )
        })?;
        return Ok(serde_json::json!({
            "backend": "HEADLESS_DXF",
            "workflow": resp.workflow,
            "verification_level": resp.verification_level,
            "source_fingerprint": resp.batch_preview.source_fingerprint,
            "preview_token": resp.batch_preview.preview_token,
            "batch_preview": resp.batch_preview,
            "analytical_summary": resp.analytical_summary,
        }));
    }

    let plan = cemp_dxf::compile_civil2d_workflow(&params.request).map_err(|e| {
        AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.to_string(),
            e.to_string(),
        )
    })?;
    let autocad_ops = plan
        .autocad_operations()
        .iter()
        .map(dxf_op_to_autocad_edit_op)
        .collect::<Result<Vec<_>, _>>()?;

    let worker_preview = preview_autocad_edit_workflow_with_slot(
        workspace,
        slot,
        &AutocadEditPreviewParams {
            instance_id: params.instance_id.clone(),
            document_id: params.document_id.clone(),
            project_id: params.project_id.clone(),
            project_revision: params.project_revision.clone(),
            chunk_size: params.chunk_size,
            operations: autocad_ops,
        },
    )
    .await?;

    Ok(serde_json::json!({
        "backend": "LIVE_AUTOCAD_DOTNET",
        "workflow": plan.workflow_name,
        "verification_level": "WorkflowVerified (2D drafting only; not structural design verification)",
        "document_id": worker_preview.get("document_id").cloned().unwrap_or(serde_json::Value::Null),
        "drawing_state_digest": worker_preview.get("drawing_state_digest").cloned().unwrap_or(serde_json::Value::Null),
        "preview_token": worker_preview.get("preview_token").cloned().unwrap_or(serde_json::Value::Null),
        "worker_preview": worker_preview,
        "analytical_summary": plan.analytical_summary,
    }))
}

pub async fn apply_autocad_civil2d_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadCivil2dWorkflowApplyParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if !params.approved {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approved=true is required for cemp_autocad_civil2d_apply".into(),
        ));
    }
    if params.approval_reference.trim().is_empty() {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approval_reference cannot be empty".into(),
        ));
    }

    if let Some(ref raw_dxf) = params.dxf_fallback_path {
        let safe_dxf = resolve_safe_workspace_path(workspace, raw_dxf)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        let unit_override = parse_dxf_units(params.unit_override.as_deref()).map_err(|e| {
            AutocadWorkflowError::OperationFailed(CAP_AUTOCAD_DRAWING_EDIT_APPLY.to_string(), e)
        })?;
        let expected_fp = params
            .expected_source_fingerprint
            .clone()
            .or_else(|| params.expected_drawing_state_digest.clone())
            .ok_or_else(|| {
                AutocadWorkflowError::OperationFailed(
                    CAP_AUTOCAD_DRAWING_EDIT_APPLY.to_string(),
                    "expected_source_fingerprint is required for DXF fallback apply".into(),
                )
            })?;
        let output_abs = match params.output_path {
            Some(ref p) => Some(
                resolve_safe_workspace_path(workspace, p)
                    .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?
                    .to_string_lossy()
                    .into_owned(),
            ),
            None => None,
        };
        let project_revision = params
            .project_revision
            .as_deref()
            .and_then(|s| s.parse::<u64>().ok());
        let report = cemp_dxf::apply_dxf_civil2d(
            &safe_dxf,
            Some(workspace),
            &cemp_dxf::DxfCivil2dApplyRequest {
                unit_override,
                project_id: params.project_id.clone(),
                project_revision,
                chunk_size: params.chunk_size.map(|c| c.max(1) as usize),
                expected_source_fingerprint: expected_fp,
                preview_token: params.preview_token.clone(),
                approved: params.approved,
                approval_reference: params.approval_reference.clone(),
                output_path: output_abs,
                request: params.request.clone(),
            },
        )
        .map_err(|e| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_EDIT_APPLY.to_string(),
                e.to_string(),
            )
        })?;
        if workspace.join("manifest.json").is_file() {
            if let Ok(rel) = Path::new(&report.batch_report.target_path).strip_prefix(workspace) {
                let _ = ArtifactManifest::register_artifact_with_lock(
                    workspace,
                    &rel.to_string_lossy(),
                    ArtifactType::DrawingDxf,
                );
            }
        }
        return Ok(serde_json::json!({
            "backend": "HEADLESS_DXF",
            "workflow": report.workflow,
            "verification_level": report.verification_level,
            "readback_verified": report.readback_verified,
            "batch_report": report.batch_report,
            "analytical_summary": report.analytical_summary,
        }));
    }

    let document_id = params.document_id.clone().ok_or_else(|| {
        AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_EDIT_APPLY.to_string(),
            "document_id is required for live AutoCAD apply".into(),
        )
    })?;
    let expected_digest = params
        .expected_drawing_state_digest
        .clone()
        .or_else(|| params.expected_source_fingerprint.clone())
        .ok_or_else(|| {
            AutocadWorkflowError::OperationFailed(
                CAP_AUTOCAD_DRAWING_EDIT_APPLY.to_string(),
                "expected_drawing_state_digest is required for live AutoCAD apply".into(),
            )
        })?;

    let mut plan = cemp_dxf::compile_civil2d_workflow(&params.request).map_err(|e| {
        AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_EDIT_APPLY.to_string(),
            e.to_string(),
        )
    })?;
    let autocad_ops = plan
        .autocad_operations()
        .iter()
        .map(dxf_op_to_autocad_edit_op)
        .collect::<Result<Vec<_>, _>>()?;

    let worker_apply = apply_autocad_edit_workflow_with_slot(
        workspace,
        slot,
        &AutocadEditApplyParams {
            instance_id: params.instance_id.clone(),
            document_id,
            project_id: params.project_id.clone(),
            project_revision: params.project_revision.clone(),
            chunk_size: params.chunk_size,
            expected_drawing_state_digest: expected_digest,
            preview_token: params.preview_token.clone(),
            approved: params.approved,
            approval_reference: params.approval_reference.clone(),
            fail_on_chunk_index: None,
            inject_readback_mismatch_target: None,
            operations: autocad_ops,
        },
    )
    .await?;

    let created_handles: Vec<String> = worker_apply
        .get("created_handles")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let readback_verified = worker_apply
        .get("readback_verified")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    plan.assign_handles(&created_handles, true);

    Ok(serde_json::json!({
        "backend": "LIVE_AUTOCAD_DOTNET",
        "workflow": plan.workflow_name,
        "verification_level": "WorkflowVerified (2D drafting only; not structural design verification)",
        "readback_verified": readback_verified,
        "updated_drawing_state_digest": worker_apply.get("updated_drawing_state_digest").cloned().unwrap_or(serde_json::Value::Null),
        "created_handles": created_handles,
        "analytical_summary": plan.analytical_summary,
        "worker_apply": worker_apply,
    }))
}

fn validate_edit_ops_pr10(
    ops: &[AutocadEditOpParams],
    cap_id: &str,
) -> Result<(), AutocadWorkflowError> {
    let err = |msg: String| AutocadWorkflowError::OperationFailed(cap_id.to_string(), msg);
    for op in ops {
        if op.op == "create_extruded_solid_3d" {
            if let Some(ref cs) = op.coordinate_system {
                let norm = cs.trim().to_ascii_uppercase();
                if norm != "WCS" && norm != "UCS" {
                    return Err(err(format!(
                        "ERR_INVALID_COORDINATE_SYSTEM: coordinate_system must be 'WCS' or 'UCS', got '{cs}'"
                    )));
                }
            }
            if let Some(elev) = op.base_elevation_z {
                if !elev.is_finite() {
                    return Err(err(
                        "ERR_INVALID_ELEVATION: base_elevation_z must be finite".into(),
                    ));
                }
            }
            let h = op.extrusion_height.ok_or_else(|| {
                err("ERR_INVALID_EXTRUSION_HEIGHT: extrusion_height is required".into())
            })?;
            if !h.is_finite() || h <= 1e-6 || h > 1000.0 {
                return Err(err(
                    "ERR_INVALID_EXTRUSION_HEIGHT: extrusion_height must be finite in (1e-6, 1000.0]".into(),
                ));
            }
            if let Some(taper) = op.taper_angle_deg {
                if !taper.is_finite() || taper.abs() > 45.0 {
                    return Err(err(
                        "ERR_INVALID_TAPER_ANGLE: taper_angle_deg must be finite in [-45, 45]"
                            .into(),
                    ));
                }
            }
            let pts = op.points.as_ref().ok_or_else(|| {
                err("ERR_INVALID_SOLID_PROFILE: points closed profile is required".into())
            })?;
            if pts.len() < 3 {
                return Err(err(
                    "ERR_INVALID_SOLID_PROFILE: points requires at least 3 vertices".into(),
                ));
            }
            for pt in pts {
                if pt.len() < 2 || !pt.iter().all(|v| v.is_finite()) {
                    return Err(err(
                        "ERR_INVALID_SOLID_PROFILE: profile vertices must have finite coordinates"
                            .into(),
                    ));
                }
            }
        }
    }
    Ok(())
}

// =============================================================================
// PR-10 Multi-DWG Drawing-Set Preflight & Bounded Batch Plot
// =============================================================================

pub const MAX_DRAWING_SET_BATCH_SIZE: usize = 25;
pub const MAX_DRAWING_SET_PDF_OUTPUTS: usize = 100;
const DRAWING_SET_TOKEN_DOMAIN: &str = "autocad_drawing_set_batch_plot_v1";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadDrawingSetPreviewParams {
    pub drawing_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_drawings: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_names: Option<Vec<String>>,
    pub output_directory: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_into_single_pdf_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stylesheet_ctb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadDrawingSetApplyParams {
    pub drawing_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_drawings: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_names: Option<Vec<String>>,
    pub output_directory: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_into_single_pdf_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stylesheet_ctb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    pub expected_drawing_set_sha256s: BTreeMap<String, String>,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutocadDrawingSetItemPreflight {
    pub relative_path: String,
    pub format: String,
    pub exists: bool,
    pub size_bytes: Option<u64>,
    pub sha256: Option<String>,
    pub header_version: Option<String>,
    pub layout_count: Option<usize>,
    pub ready_for_batch_plot: bool,
    pub blocker_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutocadDrawingSetItemResult {
    pub relative_path: String,
    pub status: String,
    pub plotted_pdf_paths: Vec<String>,
    pub error: Option<String>,
}

fn inspect_drawing_file_for_set(
    workspace: &Path,
    raw_path: &str,
    unit_override: Option<&str>,
    accore_available: bool,
) -> Result<AutocadDrawingSetItemPreflight, AutocadWorkflowError> {
    let err = |msg: String| {
        AutocadWorkflowError::OperationFailed("cemp_autocad_drawing_set_preview".to_string(), msg)
    };
    let safe_path = resolve_safe_workspace_path(workspace, raw_path)
        .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
    let rel = safe_path
        .strip_prefix(workspace)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| raw_path.replace('\\', "/"));
    let ext = safe_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "dwg" && ext != "dxf" {
        return Err(err(format!(
            "ERR_UNSUPPORTED_EXTENSION: drawing '{rel}' must be '.dwg' or '.dxf'"
        )));
    }
    if !safe_path.is_file() {
        return Ok(AutocadDrawingSetItemPreflight {
            relative_path: rel,
            format: ext.to_ascii_uppercase(),
            exists: false,
            size_bytes: None,
            sha256: None,
            header_version: None,
            layout_count: None,
            ready_for_batch_plot: false,
            blocker_reason: Some("Drawing file does not exist on disk.".into()),
        });
    }
    let meta = std::fs::metadata(&safe_path).map_err(|e| err(e.to_string()))?;
    let (_, sha256) = cemp_project::cross_artifact::sha256_workspace_file_safe(workspace, &rel)
        .map_err(|e| err(e.to_string()))?;

    if ext == "dwg" {
        let mut header = [0u8; 6];
        let mut f = std::fs::File::open(&safe_path).map_err(|e| err(e.to_string()))?;
        let n = std::io::Read::read(&mut f, &mut header).map_err(|e| err(e.to_string()))?;
        let ver_str = if n == 6 && header.starts_with(b"AC10") {
            Some(String::from_utf8_lossy(&header).to_string())
        } else {
            None
        };
        let (ready, blocker) = if ver_str.is_none() {
            (
                false,
                Some(
                    "Unrecognized or corrupt DWG binary header (expected AC10xx signature).".into(),
                ),
            )
        } else if !accore_available {
            (
                false,
                Some("AutoCAD CoreConsole (accoreconsole.exe) is not installed on this host for headless DWG PDF plotting.".into()),
            )
        } else {
            (true, None)
        };
        return Ok(AutocadDrawingSetItemPreflight {
            relative_path: rel,
            format: "DWG".into(),
            exists: true,
            size_bytes: Some(meta.len()),
            sha256: Some(sha256),
            header_version: ver_str,
            layout_count: None,
            ready_for_batch_plot: ready,
            blocker_reason: blocker,
        });
    }

    let uo = parse_dxf_units(unit_override).map_err(err)?;
    match cemp_dxf::inspect_dxf_extents_and_outliers(&safe_path, uo, true, None) {
        Ok(report) => {
            Ok(AutocadDrawingSetItemPreflight {
                relative_path: rel,
                format: "DXF".into(),
                exists: true,
                size_bytes: Some(meta.len()),
                sha256: Some(sha256),
                header_version: Some("DXF".into()),
                layout_count: Some(
                    report
                        .per_layer_extents
                        .as_ref()
                        .map(|m| m.len().max(1))
                        .unwrap_or(1),
                ),
                ready_for_batch_plot: accore_available,
                blocker_reason: if accore_available {
                    None
                } else {
                    Some("Headless DXF PDF plotting requires AutoCAD CoreConsole (accoreconsole.exe).".into())
                },
            })
        }
        Err(e) => Ok(AutocadDrawingSetItemPreflight {
            relative_path: rel,
            format: "DXF".into(),
            exists: true,
            size_bytes: Some(meta.len()),
            sha256: Some(sha256),
            header_version: None,
            layout_count: None,
            ready_for_batch_plot: false,
            blocker_reason: Some(format!("DXF preflight inspection failed: {e}")),
        }),
    }
}

fn drawing_set_plan_sha256(
    items: &[AutocadDrawingSetItemPreflight],
    output_dir_rel: &str,
    layout_names: Option<&[String]>,
    merge_rel: Option<&str>,
    overwrite: bool,
    project_id: Option<&str>,
    project_revision: Option<u64>,
) -> String {
    use sha2::{Digest, Sha256};
    let manifest: Vec<(&str, Option<&str>)> = items
        .iter()
        .map(|i| (i.relative_path.as_str(), i.sha256.as_deref()))
        .collect();
    let payload = serde_json::json!({
        "items": manifest,
        "output_dir": output_dir_rel,
        "layout_names": layout_names,
        "merge_pdf": merge_rel,
        "overwrite": overwrite,
        "project_id": project_id,
        "project_revision": project_revision,
    });
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&payload).unwrap_or_default());
    hex::encode(hasher.finalize())
}

fn locate_accoreconsole_from_diag(
    diag: &crate::workflows::autocad::AutocadPreflightDiagnostics,
) -> Option<std::path::PathBuf> {
    diag.checks
        .iter()
        .find(|c| c.check == "AUTOCAD_HOST" && c.passed)
        .and_then(|c| c.details.as_deref())
        .and_then(|p| {
            let acad_path = Path::new(p);
            if acad_path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("accoreconsole.exe"))
                && acad_path.is_file()
            {
                Some(acad_path.to_path_buf())
            } else {
                acad_path
                    .parent()
                    .map(|dir| dir.join("accoreconsole.exe"))
                    .filter(|cand| cand.is_file())
            }
        })
}

pub async fn preview_autocad_drawing_set_workflow_with_slot(
    workspace: &Path,
    _slot: &PersistentWorkerSlot,
    params: &AutocadDrawingSetPreviewParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    let err = |msg: String| {
        AutocadWorkflowError::OperationFailed("cemp_autocad_drawing_set_preview".into(), msg)
    };
    let limit = params.max_drawings.unwrap_or(10);
    if limit == 0 || limit > MAX_DRAWING_SET_BATCH_SIZE {
        return Err(err(format!(
            "ERR_INVALID_BATCH_BOUND: max_drawings must be in 1..={MAX_DRAWING_SET_BATCH_SIZE}"
        )));
    }
    if params.drawing_paths.is_empty() {
        return Err(err(
            "ERR_EMPTY_DRAWING_SET: drawing_paths cannot be empty".into()
        ));
    }
    if params.drawing_paths.len() > limit {
        return Err(err(format!(
            "ERR_DRAWING_SET_LIMIT_EXCEEDED: received {} drawings, limit is {limit}",
            params.drawing_paths.len()
        )));
    }

    let safe_out_dir = resolve_safe_workspace_path(workspace, &params.output_directory)
        .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
    let out_dir_rel = safe_out_dir
        .strip_prefix(workspace)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| params.output_directory.replace('\\', "/"));

    let merge_rel = if let Some(ref raw_merge) = params.merge_into_single_pdf_path {
        let safe_merge = resolve_safe_workspace_path(workspace, raw_merge)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        if safe_merge
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref()
            != Some("pdf")
        {
            return Err(err(
                "ERR_INVALID_MERGE_PATH: merge_into_single_pdf_path must end with .pdf".into(),
            ));
        }
        Some(
            safe_merge
                .strip_prefix(workspace)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| raw_merge.replace('\\', "/")),
        )
    } else {
        None
    };

    if let Some(ref ctb) = params.stylesheet_ctb {
        let _ = resolve_safe_workspace_path(workspace, ctb)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
    }

    let diag = crate::workflows::autocad::run_autocad_preflight_diagnostics();
    let accore_opt = locate_accoreconsole_from_diag(&diag);
    let accore_available = accore_opt.is_some();

    let mut seen = std::collections::BTreeSet::new();
    let mut items = Vec::with_capacity(params.drawing_paths.len());
    for raw in &params.drawing_paths {
        let item = inspect_drawing_file_for_set(
            workspace,
            raw,
            params.unit_override.as_deref(),
            accore_available,
        )?;
        if !seen.insert(item.relative_path.to_ascii_lowercase()) {
            return Err(err(format!(
                "ERR_DUPLICATE_DRAWING_PATH: duplicate drawing path '{}'",
                item.relative_path
            )));
        }
        items.push(item);
    }

    let overwrite = params.overwrite.unwrap_or(false);
    let proj_rev = params
        .project_revision
        .as_deref()
        .and_then(|s| s.parse::<u64>().ok());
    let plan_sha = drawing_set_plan_sha256(
        &items,
        &out_dir_rel,
        params.layout_names.as_deref(),
        merge_rel.as_deref(),
        overwrite,
        params.project_id.as_deref(),
        proj_rev,
    );
    let preview_token = cemp_project::security::SignedApprovalToken::issue(
        DRAWING_SET_TOKEN_DOMAIN,
        &plan_sha,
        params.project_id.as_deref(),
        proj_rev,
        cemp_project::security::DEFAULT_APPROVAL_TTL_SECONDS,
    )
    .map_err(err)?;

    let mut expected_sha_map = BTreeMap::new();
    let mut ready_count = 0usize;
    let mut blocked_count = 0usize;
    for item in &items {
        if let Some(ref s) = item.sha256 {
            expected_sha_map.insert(item.relative_path.clone(), s.clone());
        }
        if item.ready_for_batch_plot {
            ready_count += 1;
        } else {
            blocked_count += 1;
        }
    }

    Ok(serde_json::json!({
        "workflow": "autocad_drawing_set_preflight",
        "drawing_count": items.len(),
        "max_drawings": limit,
        "ready_count": ready_count,
        "blocked_count": blocked_count,
        "accoreconsole_available": accore_available,
        "output_directory": out_dir_rel,
        "merge_into_single_pdf_path": merge_rel,
        "plan_sha256": plan_sha,
        "preview_token": preview_token,
        "expected_drawing_set_sha256s": expected_sha_map,
        "items": items,
    }))
}

pub async fn apply_autocad_drawing_set_workflow_with_slot(
    workspace: &Path,
    _slot: &PersistentWorkerSlot,
    params: &AutocadDrawingSetApplyParams,
) -> Result<serde_json::Value, AutocadWorkflowError> {
    if !params.approved {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approved=true is required for cemp_autocad_drawing_set_apply".into(),
        ));
    }
    if params.approval_reference.trim().is_empty() {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approval_reference cannot be empty".into(),
        ));
    }
    let err = |msg: String| {
        AutocadWorkflowError::OperationFailed("cemp_autocad_drawing_set_apply".into(), msg)
    };
    let limit = params.max_drawings.unwrap_or(10);
    if limit == 0 || limit > MAX_DRAWING_SET_BATCH_SIZE {
        return Err(err(format!(
            "ERR_INVALID_BATCH_BOUND: max_drawings must be in 1..={MAX_DRAWING_SET_BATCH_SIZE}"
        )));
    }
    if params.drawing_paths.is_empty() || params.drawing_paths.len() > limit {
        return Err(err(format!(
            "ERR_DRAWING_SET_LIMIT_EXCEEDED: drawing_paths length {} outside 1..={limit}",
            params.drawing_paths.len()
        )));
    }

    let safe_out_dir = resolve_safe_workspace_path(workspace, &params.output_directory)
        .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
    let out_dir_rel = safe_out_dir
        .strip_prefix(workspace)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| params.output_directory.replace('\\', "/"));

    let merge_safe_opt = if let Some(ref raw_merge) = params.merge_into_single_pdf_path {
        let safe_merge = resolve_safe_workspace_path(workspace, raw_merge)
            .map_err(|e| AutocadWorkflowError::ExportVerification(e.to_string()))?;
        let rel = safe_merge
            .strip_prefix(workspace)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| raw_merge.replace('\\', "/"));
        Some((safe_merge, rel))
    } else {
        None
    };

    let diag = crate::workflows::autocad::run_autocad_preflight_diagnostics();
    let accore_opt = locate_accoreconsole_from_diag(&diag);
    let accore_available = accore_opt.is_some();

    let mut seen = std::collections::BTreeSet::new();
    let mut items = Vec::with_capacity(params.drawing_paths.len());
    for raw in &params.drawing_paths {
        let item = inspect_drawing_file_for_set(
            workspace,
            raw,
            params.unit_override.as_deref(),
            accore_available,
        )?;
        if !seen.insert(item.relative_path.to_ascii_lowercase()) {
            return Err(err(format!(
                "ERR_DUPLICATE_DRAWING_PATH: duplicate drawing path '{}'",
                item.relative_path
            )));
        }
        let expected = params
            .expected_drawing_set_sha256s
            .get(&item.relative_path)
            .ok_or_else(|| {
                err(format!(
                    "STALE_DRAWING_SET: missing expected_drawing_set_sha256s entry for '{}'",
                    item.relative_path
                ))
            })?;
        if item.sha256.as_deref() != Some(expected.as_str()) {
            return Err(err(format!(
                "STALE_DRAWING_SET: drawing '{}' changed or became unreadable after preview",
                item.relative_path
            )));
        }
        items.push(item);
    }

    let overwrite = params.overwrite.unwrap_or(false);
    let proj_rev = params
        .project_revision
        .as_deref()
        .and_then(|s| s.parse::<u64>().ok());
    let plan_sha = drawing_set_plan_sha256(
        &items,
        &out_dir_rel,
        params.layout_names.as_deref(),
        merge_safe_opt.as_ref().map(|(_, r)| r.as_str()),
        overwrite,
        params.project_id.as_deref(),
        proj_rev,
    );
    cemp_project::security::SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.preview_token,
        DRAWING_SET_TOKEN_DOMAIN,
        &plan_sha,
        params.project_id.as_deref(),
        proj_rev,
    )
    .map_err(|e| AutocadWorkflowError::ApprovalRequired(e.to_string()))?;

    let accore_exe = accore_opt.ok_or_else(|| {
        err("MISSING_VENDOR_HOST: AutoCAD CoreConsole (accoreconsole.exe) is not installed on this host for multi-DWG batch plotting.".into())
    })?;

    std::fs::create_dir_all(&safe_out_dir).map_err(|e| err(e.to_string()))?;
    let mut results = Vec::with_capacity(items.len());
    let mut all_pdfs = Vec::new();
    let has_manifest = workspace.join("manifest.json").is_file();

    for item in &items {
        if all_pdfs.len() >= MAX_DRAWING_SET_PDF_OUTPUTS {
            results.push(AutocadDrawingSetItemResult {
                relative_path: item.relative_path.clone(),
                status: "skipped_output_cap".into(),
                plotted_pdf_paths: Vec::new(),
                error: Some(format!(
                    "Exceeded max {MAX_DRAWING_SET_PDF_OUTPUTS} PDF outputs per batch."
                )),
            });
            continue;
        }
        if let Some(ref blocker) = item.blocker_reason {
            results.push(AutocadDrawingSetItemResult {
                relative_path: item.relative_path.clone(),
                status: "blocked".into(),
                plotted_pdf_paths: Vec::new(),
                error: Some(blocker.clone()),
            });
            continue;
        }
        let dwg_abs = workspace.join(&item.relative_path);
        let stem = dwg_abs
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("drawing");
        let target_pdf = safe_out_dir.join(format!("{stem}.pdf"));
        if target_pdf.exists() && !overwrite {
            results.push(AutocadDrawingSetItemResult {
                relative_path: item.relative_path.clone(),
                status: "blocked_existing_output".into(),
                plotted_pdf_paths: Vec::new(),
                error: Some(format!(
                    "Output '{}' already exists and overwrite != true.",
                    target_pdf.display()
                )),
            });
            continue;
        }

        let scr_path = safe_out_dir.join(format!(".cemp_plot_{stem}.scr"));
        let pdf_fwd = target_pdf.to_string_lossy().replace('\\', "/");
        let scr_body = format!("_-EXPORT\n_PDF\n_A\n\"{pdf_fwd}\"\n_QUIT\n_Y\n");
        std::fs::write(&scr_path, &scr_body).map_err(|e| err(e.to_string()))?;

        let mut cmd = std::process::Command::new(&accore_exe);
        cemp_adapter_api::prepare_std_command(&mut cmd);
        cmd.arg("/i")
            .arg(&dwg_abs)
            .arg("/s")
            .arg(&scr_path)
            .arg("/l")
            .arg("en-US")
            .current_dir(workspace);
        let out = cmd.output();
        let _ = std::fs::remove_file(&scr_path);

        match out {
            Ok(o) if o.status.success() && target_pdf.is_file() => {
                let bytes = std::fs::read(&target_pdf).unwrap_or_default();
                if bytes.starts_with(b"%PDF-") && bytes.len() > 64 {
                    let rel_pdf = target_pdf
                        .strip_prefix(workspace)
                        .map(|p| p.to_string_lossy().replace('\\', "/"))
                        .unwrap_or_else(|_| target_pdf.to_string_lossy().into_owned());
                    if has_manifest {
                        let _ = ArtifactManifest::register_artifact_with_lock(
                            workspace,
                            &rel_pdf,
                            ArtifactType::ReportPdf,
                        );
                    }
                    all_pdfs.push(rel_pdf.clone());
                    results.push(AutocadDrawingSetItemResult {
                        relative_path: item.relative_path.clone(),
                        status: "plotted".into(),
                        plotted_pdf_paths: vec![rel_pdf],
                        error: None,
                    });
                } else {
                    results.push(AutocadDrawingSetItemResult {
                        relative_path: item.relative_path.clone(),
                        status: "failed".into(),
                        plotted_pdf_paths: Vec::new(),
                        error: Some("Emitted file failed PDF header/size verification.".into()),
                    });
                }
            }
            Ok(o) => {
                results.push(AutocadDrawingSetItemResult {
                    relative_path: item.relative_path.clone(),
                    status: "failed".into(),
                    plotted_pdf_paths: Vec::new(),
                    error: Some(format!(
                        "CoreConsole exited with {}: {}",
                        o.status,
                        String::from_utf8_lossy(&o.stderr).trim()
                    )),
                });
            }
            Err(e) => {
                results.push(AutocadDrawingSetItemResult {
                    relative_path: item.relative_path.clone(),
                    status: "failed".into(),
                    plotted_pdf_paths: Vec::new(),
                    error: Some(format!("Failed to run CoreConsole: {e}")),
                });
            }
        }
    }

    let plotted_count = results.iter().filter(|r| r.status == "plotted").count();
    let failed_count = results.len() - plotted_count;
    Ok(serde_json::json!({
        "workflow": "autocad_drawing_set_batch_plot",
        "approval_reference": params.approval_reference,
        "drawing_count": items.len(),
        "plotted_count": plotted_count,
        "failed_or_blocked_count": failed_count,
        "plotted_pdf_paths": all_pdfs,
        "results": results,
    }))
}
