use crate::analysis::{
    evaluate_selection_filter_on_drawing, replace_text_pattern, selection_handles_sha256,
    DxfSelectionFilter,
};
use crate::cad_model::{
    convert_dxf_entity, resolve_drawing_units, strip_mtext_formatting, DxfCadEntityKind,
    DxfDimensionSubtype, DxfVertex2D,
};
use crate::error::DxfError;
use crate::query::{load_dxf_document, MAX_DXF_QUERY_LIMIT};
use crate::raw_scan::{
    classify_dxf_entity, compute_bytes_sha256, DxfEntitySupportClass, DxfOrderedEntityToken,
    DxfPreservationSummary, DxfRawCodePair, RawHatchEntity, RawPreservedEntity,
};
use crate::units::DxfDrawingUnits;
use cemp_geometry::topology2d::{
    audit_topology_2d, break_curve_2d, chamfer_lines_2d, compute_divide_or_measure_points_2d,
    compute_polar_array_transforms, compute_rectangular_array_transforms, extend_curve_2d,
    fillet_lines_2d, fillet_polyline_2d, generate_revision_cloud_vertices_2d,
    join_curves_to_polyline_2d, polyline_to_atomic_curves, reverse_polyline_vertices,
    simplify_polyline_rdp, trace_closed_boundary_loops_2d, trim_curve_2d, Curve2d, EndSelector,
    Pt2, TopologyAuditEntity, TrimResult2d, Vertex2d,
};
use cemp_geometry::GeometricTolerance;
use cemp_project::manifest::resolve_safe_workspace_path;
use cemp_project::security::{
    write_file_atomically, SignedApprovalToken, DEFAULT_APPROVAL_TTL_SECONDS,
};
use dxf::entities::{
    AngularThreePointDimension, Arc, Attribute, AttributeDefinition, Circle, DimensionBase,
    Ellipse, Entity, EntityCommon, EntityType, Insert, Line, LwPolyline, ModelPoint,
    OrdinateDimension, RadialDimension, Ray, RotatedDimension, Solid, Spline, Text, XLine,
};
use dxf::enums::{
    AcadVersion, AngleFormat, AttachmentPoint, BackgroundFillSetting, DimensionType, DrawingUnits,
    HorizontalTextJustification, UnitFormat, Units, VerticalTextJustification,
};
use dxf::objects::{Object, ObjectType, XRecordObject};
use dxf::tables::{DimStyle, Layer, LineType, Style, View};
use dxf::{Block, CodePair, Color, Drawing, LwPolylineVertex, Point, Vector};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const DXF_BATCH_APPLY_TOKEN_DOMAIN: &str = "cemp.dxf.batch.apply.v1";
pub const DEFAULT_DXF_MUTATION_CHUNK_SIZE: usize = 500;
pub const MAX_DXF_MUTATION_CHUNK_SIZE: usize = 1_000;
pub const MAX_DXF_BATCH_TOTAL_OPERATIONS: usize = 25_000;

/// Strict CAD-X2 drafting system variable whitelist shared across headless DXF & Rust MCP (`#04`).
pub const ALLOWED_DRAFTING_SYSVARS: &[(&str, &str, Option<f64>, Option<f64>)] = &[
    ("LTSCALE", "double", Some(1e-6), Some(1e6)),
    ("CELTSCALE", "double", Some(1e-6), Some(1e6)),
    ("PSLTSCALE", "int", Some(0.0), Some(1.0)),
    ("MSLTSCALE", "int", Some(0.0), Some(1.0)),
    ("DIMSCALE", "double", Some(0.0), Some(1e6)),
    ("ANNOALLVISIBLE", "int", Some(0.0), Some(1.0)),
    ("CANNOSCALE", "string", None, None),
    ("TEXTSIZE", "double", Some(1e-6), Some(1e6)),
    ("MIRRTEXT", "int", Some(0.0), Some(1.0)),
    ("PDMODE", "int", Some(0.0), Some(100.0)),
    ("PDSIZE", "double", Some(-1e6), Some(1e6)),
    ("FILLMODE", "int", Some(0.0), Some(1.0)),
    ("LWDISPLAY", "int", Some(0.0), Some(1.0)),
    ("PLINEWID", "double", Some(0.0), Some(1e6)),
    ("ORTHOMODE", "int", Some(0.0), Some(1.0)),
    ("OSMODE", "int", Some(0.0), Some(32767.0)),
];

fn default_attdef_height() -> f64 {
    0.25
}

/// Attribute definition descriptor inside [`DxfMutationOp::BlockDefine`] (`#41`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfAttdefSpec {
    pub tag: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub default_value: String,
    #[serde(default)]
    pub position_m: [f64; 3],
    #[serde(default = "default_attdef_height")]
    pub height_m: f64,
    #[serde(default)]
    pub is_constant: Option<bool>,
    #[serde(default)]
    pub is_preset: Option<bool>,
    #[serde(default)]
    pub layer: Option<String>,
}

/// In-place block instance attribute update target (`#43`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfBlockAttributeUpdate {
    pub handle: String,
    pub attributes: BTreeMap<String, String>,
}

type ChunkOpHandles = (Vec<String>, Vec<String>, Vec<String>);

/// Strict closed enum of typed headless DXF mutation operations (all coordinates/lengths in SI meters,
/// angles in degrees unless explicitly suffixed `_rad`).
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum DxfMutationOp {
    CreateLayer {
        name: String,
        #[serde(default)]
        color_index: Option<i16>,
        #[serde(default)]
        linetype: Option<String>,
        #[serde(default)]
        lineweight: Option<i16>,
        #[serde(default)]
        is_frozen: bool,
        #[serde(default)]
        is_locked: bool,
        #[serde(default = "default_true")]
        is_on: bool,
    },
    SetLayerProperties {
        name: String,
        #[serde(default)]
        color_index: Option<i16>,
        #[serde(default)]
        linetype: Option<String>,
        #[serde(default)]
        lineweight: Option<i16>,
        #[serde(default)]
        is_frozen: Option<bool>,
        #[serde(default)]
        is_locked: Option<bool>,
        #[serde(default)]
        is_off: Option<bool>,
    },
    CreateLine {
        start_m: [f64; 3],
        end_m: [f64; 3],
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreateCircle {
        center_m: [f64; 3],
        radius_m: f64,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreateArc {
        center_m: [f64; 3],
        radius_m: f64,
        start_angle_rad: f64,
        end_angle_rad: f64,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreateLwPolyline {
        vertices: Vec<DxfVertex2D>,
        is_closed: bool,
        layer: String,
        #[serde(default)]
        elevation_m: f64,
        #[serde(default)]
        color_index: Option<i16>,
    },
    InsertBlock {
        block_name: String,
        insertion_point_m: [f64; 3],
        #[serde(default = "default_unit_scale")]
        scale: [f64; 3],
        #[serde(default)]
        rotation_deg: f64,
        layer: String,
        #[serde(default)]
        attributes: BTreeMap<String, String>,
    },
    CreateText {
        value: String,
        location_m: [f64; 3],
        height_m: f64,
        #[serde(default)]
        rotation_deg: f64,
        layer: String,
        #[serde(default)]
        style: Option<String>,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreateDimension {
        subtype: DxfDimensionSubtype,
        point1_m: [f64; 3],
        point2_m: [f64; 3],
        text_mid_point_m: [f64; 3],
        layer: String,
        #[serde(default)]
        dim_style: Option<String>,
        #[serde(default)]
        override_text: Option<String>,
    },
    Move {
        handles: Vec<String>,
        delta_m: [f64; 3],
    },
    Copy {
        handles: Vec<String>,
        delta_m: [f64; 3],
        #[serde(default)]
        target_layer: Option<String>,
    },
    Rotate {
        handles: Vec<String>,
        base_point_m: [f64; 3],
        angle_deg: f64,
    },
    Scale {
        handles: Vec<String>,
        base_point_m: [f64; 3],
        factor: f64,
    },
    Mirror {
        handles: Vec<String>,
        axis_p1_m: [f64; 3],
        axis_p2_m: [f64; 3],
        #[serde(default)]
        erase_source: bool,
    },
    Offset {
        handles: Vec<String>,
        distance_m: f64,
        #[serde(default)]
        side_point_m: Option<[f64; 3]>,
    },
    Erase {
        handles: Vec<String>,
    },
    SetProperties {
        handles: Vec<String>,
        #[serde(default)]
        target_layer: Option<String>,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreatePointOrDivide {
        #[serde(default)]
        points_m: Option<Vec<[f64; 3]>>,
        #[serde(default)]
        along_curve_handle: Option<String>,
        #[serde(default)]
        equal_segments: Option<usize>,
        #[serde(default)]
        spacing_m: Option<f64>,
        #[serde(default)]
        block_name: Option<String>,
        #[serde(default)]
        align_block_to_tangent: Option<bool>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreateEllipse {
        center_m: [f64; 3],
        major_axis_m: [f64; 3],
        radius_ratio: f64,
        #[serde(default)]
        start_angle_rad: Option<f64>,
        #[serde(default)]
        end_angle_rad: Option<f64>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreateSpline {
        #[serde(default)]
        fit_points_m: Option<Vec<[f64; 3]>>,
        #[serde(default)]
        control_points_m: Option<Vec<[f64; 3]>>,
        #[serde(default)]
        knots: Option<Vec<f64>>,
        #[serde(default)]
        degree: Option<i32>,
        #[serde(default)]
        is_closed: Option<bool>,
        #[serde(default)]
        start_tangent: Option<[f64; 3]>,
        #[serde(default)]
        end_tangent: Option<[f64; 3]>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreateRayOrXline {
        sub_kind: String,
        base_point_m: [f64; 3],
        #[serde(default)]
        direction_vector: Option<[f64; 3]>,
        #[serde(default)]
        angle_deg: Option<f64>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreateDonutOrSolid2d {
        sub_kind: String,
        #[serde(default)]
        center_m: Option<[f64; 3]>,
        #[serde(default)]
        inner_diameter_m: Option<f64>,
        #[serde(default)]
        outer_diameter_m: Option<f64>,
        #[serde(default)]
        corners_m: Option<Vec<[f64; 3]>>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    #[serde(rename = "create_region_2d", alias = "create_region2d")]
    CreateRegion2d {
        outer_curve_handles: Vec<String>,
        #[serde(default)]
        inner_hole_curve_handles: Option<Vec<String>>,
        #[serde(default)]
        keep_source_curves: Option<bool>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    TrimCurves {
        handles: Vec<String>,
        cutting_edge_handles: Vec<String>,
        pick_point_m: [f64; 3],
    },
    ExtendCurves {
        handles: Vec<String>,
        boundary_edge_handles: Vec<String>,
        #[serde(default)]
        end_selector: Option<String>,
        #[serde(default)]
        pick_point_m: Option<[f64; 3]>,
    },
    FilletCurves {
        handles: Vec<String>,
        #[serde(default)]
        second_handle: Option<String>,
        radius_m: f64,
        #[serde(default)]
        trim_inputs: Option<bool>,
        #[serde(default)]
        first_pick_point_m: Option<[f64; 3]>,
        #[serde(default)]
        second_pick_point_m: Option<[f64; 3]>,
    },
    ChamferCurves {
        handles: Vec<String>,
        #[serde(default)]
        second_handle: Option<String>,
        distance_1_m: f64,
        distance_2_m: f64,
        #[serde(default)]
        trim_inputs: Option<bool>,
        #[serde(default)]
        first_pick_point_m: Option<[f64; 3]>,
        #[serde(default)]
        second_pick_point_m: Option<[f64; 3]>,
    },
    JoinCurves {
        handles: Vec<String>,
        #[serde(default)]
        fuzz_tolerance_m: Option<f64>,
        #[serde(default)]
        target_layer: Option<String>,
    },
    BreakOrSplitCurve {
        handles: Vec<String>,
        point_1_m: [f64; 3],
        #[serde(default)]
        point_2_m: Option<[f64; 3]>,
    },
    ExplodeEntities {
        handles: Vec<String>,
        #[serde(default)]
        convert_attributes_to_text: Option<bool>,
        #[serde(default)]
        erase_source: Option<bool>,
    },
    PolylineEditVertices {
        handles: Vec<String>,
        sub_action: String,
        #[serde(default)]
        vertex_index: Option<usize>,
        #[serde(default)]
        point_1_m: Option<[f64; 3]>,
        #[serde(default)]
        bulge: Option<f64>,
        #[serde(default)]
        vertices: Option<Vec<DxfVertex2D>>,
        #[serde(default)]
        is_closed: Option<bool>,
        #[serde(default)]
        constant_width_m: Option<f64>,
        #[serde(default)]
        simplify_tolerance_m: Option<f64>,
    },
    ArrayEntities {
        handles: Vec<String>,
        array_kind: String,
        #[serde(default)]
        rows: Option<usize>,
        #[serde(default)]
        columns: Option<usize>,
        #[serde(default)]
        row_spacing_m: Option<f64>,
        #[serde(default)]
        column_spacing_m: Option<f64>,
        #[serde(default)]
        grid_angle_deg: Option<f64>,
        #[serde(default)]
        center_m: Option<[f64; 3]>,
        #[serde(default)]
        item_count: Option<usize>,
        #[serde(default)]
        fill_angle_deg: Option<f64>,
        #[serde(default)]
        rotate_items: Option<bool>,
    },
    OverkillAndSnapEndpoints {
        #[serde(default)]
        handles: Option<Vec<String>>,
        #[serde(default)]
        layer: Option<String>,
        #[serde(default)]
        tolerance_m: Option<f64>,
        #[serde(default)]
        merge_collinear_overlaps: Option<bool>,
        #[serde(default)]
        snap_micro_gaps: Option<bool>,
        #[serde(default)]
        max_snap_gap_m: Option<f64>,
    },
    UnitsAndLimitsConfigure {
        #[serde(default)]
        insunits: Option<String>,
        #[serde(default)]
        measurement_system: Option<String>,
        #[serde(default)]
        linear_display_format: Option<i32>,
        #[serde(default)]
        linear_precision: Option<i16>,
        #[serde(default)]
        angular_display_format: Option<i32>,
        #[serde(default)]
        angular_precision: Option<i16>,
        #[serde(default)]
        limits_min_m: Option<[f64; 2]>,
        #[serde(default)]
        limits_max_m: Option<[f64; 2]>,
        #[serde(default)]
        limcheck: Option<bool>,
    },
    SysvarsSet {
        updates: BTreeMap<String, serde_json::Value>,
    },
    LayerRename {
        old_name: String,
        new_name: String,
    },
    LayerMerge {
        source_layers: Vec<String>,
        target_layer: String,
        #[serde(default)]
        delete_merged_layers: Option<bool>,
        #[serde(default)]
        skip_locked_layers: Option<bool>,
    },
    LayerCloneAndSetCurrent {
        sub_action: String,
        target_layer: String,
        #[serde(default)]
        source_layer: Option<String>,
        #[serde(default)]
        make_current: Option<bool>,
    },
    LayerStateManage {
        state_action: String,
        #[serde(default)]
        state_name: Option<String>,
        #[serde(default)]
        mask_flags: Option<Vec<String>>,
    },
    LinetypeLoadAndList {
        #[serde(default)]
        linetypes_to_load: Vec<String>,
        #[serde(default)]
        source_lin_file: Option<String>,
        #[serde(default)]
        list_only: Option<bool>,
    },
    TextstyleManage {
        style_action: String,
        #[serde(default)]
        style_name: Option<String>,
        #[serde(default)]
        font_file_or_family: Option<String>,
        #[serde(default)]
        fixed_height_m: Option<f64>,
        #[serde(default)]
        width_factor: Option<f64>,
        #[serde(default)]
        oblique_angle_deg: Option<f64>,
        #[serde(default)]
        set_active: Option<bool>,
    },
    DimstyleAndTablestyleManage {
        style_kind: String,
        style_action: String,
        #[serde(default)]
        style_name: Option<String>,
        #[serde(default)]
        text_style_name: Option<String>,
        #[serde(default)]
        overall_scale: Option<f64>,
        #[serde(default)]
        text_height_m: Option<f64>,
        #[serde(default)]
        arrow_size_m: Option<f64>,
        #[serde(default)]
        linear_scale_factor: Option<f64>,
        #[serde(default)]
        decimal_places: Option<i16>,
        #[serde(default)]
        set_active: Option<bool>,
    },
    BlockDefine {
        block_name: String,
        #[serde(default)]
        base_point_m: Option<[f64; 3]>,
        #[serde(default)]
        source_handles: Option<Vec<String>>,
        #[serde(default)]
        inline_entities: Option<Vec<DxfMutationOp>>,
        #[serde(default)]
        attribute_definitions: Option<Vec<DxfAttdefSpec>>,
        #[serde(default)]
        source_entity_disposition: Option<String>,
        #[serde(default)]
        overwrite_existing: Option<bool>,
    },
    BlockRenameOrReplace {
        sub_action: String,
        old_block_name: String,
        new_block_name: String,
        #[serde(default)]
        target_insert_handles: Option<Vec<String>>,
        #[serde(default)]
        purge_old_block_if_unreferenced: Option<bool>,
    },
    BlockAttributeEditOrSync {
        #[serde(default)]
        updates: Option<Vec<DxfBlockAttributeUpdate>>,
        #[serde(default)]
        attsync_block_names: Option<Vec<String>>,
        #[serde(default)]
        fail_on_missing_tag: Option<bool>,
    },
    WblockExport {
        #[serde(default)]
        block_name: Option<String>,
        #[serde(default)]
        source_handles: Option<Vec<String>>,
        #[serde(default)]
        base_point_m: Option<[f64; 3]>,
        target_file_path: String,
        #[serde(default)]
        overwrite: Option<bool>,
    },
    XrefAttachOrDetach {
        sub_action: String,
        xref_name: String,
        #[serde(default)]
        xref_file_path: Option<String>,
    },
    XrefReloadUnloadRepath {
        sub_action: String,
        xref_names: Vec<String>,
        #[serde(default)]
        new_paths: Option<BTreeMap<String, String>>,
    },
    // CAD-X3 (16 Selection/Bulk, Wipeout/Revcloud, Text, Dimension, Leader, Table, Hatch, Boundary, DrawOrder)
    ModifyWhere {
        where_filter: DxfSelectionFilter,
        #[serde(default)]
        expected_match_count: Option<usize>,
        #[serde(default)]
        expected_resolved_handles_sha256: Option<String>,
        set_action: DxfModifyWhereAction,
    },
    CreateWipeout {
        vertices_m: Vec<[f64; 2]>,
        #[serde(default)]
        show_frame: Option<bool>,
        #[serde(default)]
        send_behind_target_handles: Option<Vec<String>>,
        layer: String,
    },
    CreateRevisionCloud {
        boundary_vertices_m: Vec<[f64; 2]>,
        arc_chord_length_m: f64,
        #[serde(default)]
        revision_tag_text: Option<String>,
        #[serde(default)]
        tag_position_m: Option<[f64; 3]>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    TextReplaceAndNormalize {
        #[serde(default)]
        find_pattern: Option<String>,
        #[serde(default)]
        replace_with: Option<String>,
        #[serde(default)]
        is_regex: Option<bool>,
        #[serde(default)]
        case_sensitive: Option<bool>,
        #[serde(default)]
        strip_mtext_inline_formatting: Option<bool>,
        #[serde(default)]
        trim_whitespace: Option<bool>,
        #[serde(default)]
        allow_dimension_prefix_suffix: Option<bool>,
        #[serde(default)]
        handles: Option<Vec<String>>,
        #[serde(default)]
        layer_filter: Option<Vec<String>>,
        #[serde(default)]
        scopes: Option<Vec<String>>,
    },
    TextEditAndMask {
        handles: Vec<String>,
        #[serde(default)]
        text_value: Option<String>,
        #[serde(default)]
        text_height_m: Option<f64>,
        #[serde(default)]
        rotation_deg: Option<f64>,
        #[serde(default)]
        text_style: Option<String>,
        #[serde(default)]
        width_m: Option<f64>,
        #[serde(default)]
        justification_or_attachment: Option<String>,
        #[serde(default)]
        background_mask_enabled: Option<bool>,
        #[serde(default)]
        background_scale_factor: Option<f64>,
        #[serde(default)]
        background_aci_color: Option<i16>,
    },
    CreateDimensionExtended {
        dimension_subtype: String,
        #[serde(default)]
        vertex_or_origin_m: Option<[f64; 3]>,
        point_1_m: [f64; 3],
        #[serde(default)]
        point_2_m: Option<[f64; 3]>,
        #[serde(default)]
        line_2_start_m: Option<[f64; 3]>,
        #[serde(default)]
        line_2_end_m: Option<[f64; 3]>,
        arc_line_point_m: [f64; 3],
        #[serde(default)]
        dim_style: Option<String>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreateDimensionChainOrBaseline {
        dim_chain_mode: String,
        #[serde(default)]
        points_m: Option<Vec<[f64; 3]>>,
        #[serde(default)]
        target_polyline_handle: Option<String>,
        offset_direction_angle_deg: f64,
        first_line_offset_m: f64,
        stack_spacing_m: f64,
        #[serde(default)]
        dim_style: Option<String>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    CreateLeaderOrMleader {
        sub_kind: String,
        arrow_points_m: Vec<[f64; 3]>,
        landing_point_m: [f64; 3],
        #[serde(default)]
        dogleg_length_m: Option<f64>,
        #[serde(default)]
        text_value: Option<String>,
        #[serde(default)]
        text_height_m: Option<f64>,
        #[serde(default)]
        text_frame_box: Option<bool>,
        #[serde(default)]
        content_block_name: Option<String>,
        #[serde(default)]
        attributes: Option<BTreeMap<String, String>>,
        #[serde(default)]
        mleader_style: Option<String>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    EditMleader {
        handle: String,
        #[serde(default)]
        text_value: Option<String>,
        #[serde(default)]
        landing_point_m: Option<[f64; 3]>,
        #[serde(default)]
        add_arrow_points_m: Option<Vec<[f64; 3]>>,
        #[serde(default)]
        remove_leader_line_indices: Option<Vec<i32>>,
        #[serde(default)]
        text_height_m: Option<f64>,
    },
    CreateTable {
        insertion_point_m: [f64; 3],
        #[serde(default)]
        title: Option<String>,
        headers: Vec<String>,
        table_rows: Vec<Vec<String>>,
        column_widths_m: Vec<f64>,
        row_height_m: f64,
        text_height_m: f64,
        #[serde(default)]
        table_style: Option<String>,
        #[serde(default)]
        merged_ranges: Option<Vec<DxfTableMergeRange>>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    EditTableCells {
        handle: String,
        #[serde(default)]
        cell_patches: Option<Vec<DxfTableCellPatch>>,
        #[serde(default)]
        insert_rows_at_index: Option<usize>,
        #[serde(default)]
        insert_rows_count: Option<usize>,
        #[serde(default)]
        insert_rows_height_m: Option<f64>,
        #[serde(default)]
        delete_rows_at_index: Option<usize>,
        #[serde(default)]
        delete_rows_count: Option<usize>,
        #[serde(default)]
        merged_ranges: Option<Vec<DxfTableMergeRange>>,
    },
    CreateHatch {
        outer_boundary_handles: Vec<String>,
        #[serde(default)]
        inner_island_handles: Option<Vec<String>>,
        pattern_name: String,
        #[serde(default)]
        pattern_scale: Option<f64>,
        #[serde(default)]
        pattern_angle_deg: Option<f64>,
        #[serde(default)]
        associative: Option<bool>,
        #[serde(default)]
        hatch_style: Option<String>,
        layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    EditHatch {
        handles: Vec<String>,
        #[serde(default)]
        pattern_name: Option<String>,
        #[serde(default)]
        pattern_scale: Option<f64>,
        #[serde(default)]
        pattern_angle_deg: Option<f64>,
        #[serde(default)]
        hatch_style: Option<String>,
        #[serde(default)]
        origin_pt_m: Option<[f64; 2]>,
        #[serde(default)]
        associative: Option<bool>,
    },
    HatchBoundaryReconstructOrEdit {
        handle: String,
        sub_action: String,
        #[serde(default)]
        inner_island_handles: Option<Vec<String>>,
        #[serde(default)]
        loop_index: Option<i32>,
        #[serde(default)]
        reassociate_hatch: Option<bool>,
        #[serde(default)]
        target_layer: Option<String>,
    },
    BoundaryTrace {
        seed_points_m: Vec<[f64; 3]>,
        #[serde(default)]
        layer_filter: Option<Vec<String>>,
        #[serde(default)]
        detect_islands: Option<bool>,
        #[serde(default)]
        fuzz_tolerance_m: Option<f64>,
        target_layer: String,
        #[serde(default)]
        color_index: Option<i16>,
    },
    ManageDrawOrderAndFrames {
        sub_action: String,
        #[serde(default)]
        handles: Option<Vec<String>>,
        #[serde(default)]
        reference_handle: Option<String>,
        #[serde(default)]
        wipeout_frame_mode: Option<i32>,
    },
    LayoutLifecycle {
        sub_action: String,
        layout_name: String,
        #[serde(default)]
        target_layout_name: Option<String>,
        #[serde(default)]
        activate_after: Option<bool>,
    },
    LayoutReorderAndPageSetup {
        layout_name: String,
        #[serde(default)]
        tab_order: Option<i32>,
        #[serde(default)]
        plot_device: Option<String>,
        #[serde(default)]
        canonical_media_name: Option<String>,
        #[serde(default)]
        stylesheet_ctb_or_stb: Option<String>,
        #[serde(default)]
        orientation: Option<String>,
        #[serde(default)]
        plot_type: Option<String>,
        #[serde(default)]
        plot_window_mm: Option<[f64; 4]>,
        #[serde(default)]
        scale_to_fit: Option<bool>,
        #[serde(default)]
        center_plot: Option<bool>,
    },
    ViewportCreate {
        layout_name: String,
        paper_center_mm: [f64; 2],
        paper_width_mm: f64,
        paper_height_mm: f64,
        model_view_center_m: [f64; 2],
        #[serde(default)]
        standard_scale_ratio: Option<String>,
        #[serde(default)]
        custom_scale: Option<f64>,
        #[serde(default)]
        twist_angle_deg: Option<f64>,
        #[serde(default)]
        locked: Option<bool>,
        #[serde(default)]
        frozen_layers_in_viewport: Option<Vec<String>>,
        #[serde(default)]
        layer: Option<String>,
    },
    ViewportInspectScaleLock {
        #[serde(default)]
        layout_name: Option<String>,
        #[serde(default)]
        viewport_handle: Option<String>,
        #[serde(default)]
        inspect_only: Option<bool>,
        #[serde(default)]
        standard_scale_ratio: Option<String>,
        #[serde(default)]
        custom_scale: Option<f64>,
        #[serde(default)]
        model_view_center_m: Option<[f64; 2]>,
        #[serde(default)]
        twist_angle_deg: Option<f64>,
        #[serde(default)]
        locked: Option<bool>,
        #[serde(default)]
        freeze_layers: Option<Vec<String>>,
        #[serde(default)]
        thaw_layers: Option<Vec<String>>,
    },
    NamedViewManage {
        view_action: String,
        #[serde(default)]
        view_name: Option<String>,
        #[serde(default)]
        view_center_m: Option<[f64; 2]>,
        #[serde(default)]
        view_width_m: Option<f64>,
        #[serde(default)]
        view_height_m: Option<f64>,
        #[serde(default)]
        associated_layer_state: Option<String>,
    },
    ChangeSpace {
        source_handles: Vec<String>,
        direction: String,
        layout_name: String,
        viewport_handle: String,
    },
    BatchPlotMultiLayoutPdf {
        #[serde(default)]
        layout_names: Option<Vec<String>>,
        output_directory: String,
        #[serde(default)]
        filename_pattern: Option<String>,
        #[serde(default)]
        merge_into_single_pdf_path: Option<String>,
        #[serde(default)]
        stylesheet_ctb: Option<String>,
        #[serde(default)]
        overwrite: Option<bool>,
    },
}

/// Property action payload for `DxfMutationOp::ModifyWhere` (`#22`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfModifyWhereAction {
    #[serde(default)]
    pub target_layer: Option<String>,
    #[serde(default)]
    pub color_index: Option<i16>,
    #[serde(default)]
    pub reset_bylayer: Option<bool>,
    #[serde(default)]
    pub linetype: Option<String>,
    #[serde(default)]
    pub lineweight: Option<i16>,
    #[serde(default)]
    pub erase: Option<bool>,
}

/// Single cell patch for `DxfMutationOp::EditTableCells` (`#56`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfTableCellPatch {
    pub row: usize,
    pub col: usize,
    pub value: String,
    #[serde(default)]
    pub text_height_m: Option<f64>,
}

/// Merged cell rectangle for `DxfMutationOp::CreateTable` / `EditTableCells` (`#55`–`#56`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfTableMergeRange {
    pub top_row: usize,
    pub left_col: usize,
    pub bottom_row: usize,
    pub right_col: usize,
}

fn default_true() -> bool {
    true
}

fn default_unit_scale() -> [f64; 3] {
    [1.0, 1.0, 1.0]
}

fn is_valid_dxf_lineweight(lw: i16) -> bool {
    matches!(
        lw,
        -3 | -2
            | -1
            | 0
            | 5
            | 9
            | 13
            | 15
            | 18
            | 20
            | 25
            | 30
            | 35
            | 40
            | 50
            | 53
            | 60
            | 70
            | 80
            | 90
            | 100
            | 106
            | 120
            | 140
            | 158
            | 200
            | 211
    )
}

impl DxfMutationOp {
    pub fn validate(&self) -> Result<(), DxfError> {
        match self {
            Self::CreateLayer {
                name,
                color_index,
                linetype,
                lineweight,
                ..
            }
            | Self::SetLayerProperties {
                name,
                color_index,
                linetype,
                lineweight,
                ..
            } => {
                if name.trim().is_empty() {
                    return Err(DxfError::MutationError("layer name cannot be empty".into()));
                }
                if let Some(c) = color_index {
                    if *c <= 0 || *c > 255 {
                        return Err(DxfError::MutationError(format!(
                            "color_index must be in 1..=255, got {c}"
                        )));
                    }
                }
                if let Some(ref lt) = linetype {
                    if lt.trim().is_empty() {
                        return Err(DxfError::MutationError(
                            "layer linetype cannot be empty".into(),
                        ));
                    }
                }
                if let Some(lw) = lineweight {
                    if !is_valid_dxf_lineweight(*lw) {
                        return Err(DxfError::MutationError(format!(
                            "invalid DXF lineweight {lw}; expected -3..-1 or standard ISO hundredths of mm"
                        )));
                    }
                }
            }
            Self::CreateLine {
                start_m,
                end_m,
                layer,
                ..
            } => {
                ensure_finite_pt3(start_m, "CreateLine.start_m")?;
                ensure_finite_pt3(end_m, "CreateLine.end_m")?;
                ensure_non_empty(layer, "CreateLine.layer")?;
                let d = ((end_m[0] - start_m[0]).powi(2)
                    + (end_m[1] - start_m[1]).powi(2)
                    + (end_m[2] - start_m[2]).powi(2))
                .sqrt();
                if d <= 1e-9 {
                    return Err(DxfError::MutationError(
                        "CreateLine length must be strictly positive".into(),
                    ));
                }
            }
            Self::CreateCircle {
                center_m,
                radius_m,
                layer,
                ..
            } => {
                ensure_finite_pt3(center_m, "CreateCircle.center_m")?;
                ensure_positive_finite(*radius_m, "CreateCircle.radius_m")?;
                ensure_non_empty(layer, "CreateCircle.layer")?;
            }
            Self::CreateArc {
                center_m,
                radius_m,
                start_angle_rad,
                end_angle_rad,
                layer,
                ..
            } => {
                ensure_finite_pt3(center_m, "CreateArc.center_m")?;
                ensure_positive_finite(*radius_m, "CreateArc.radius_m")?;
                if !start_angle_rad.is_finite()
                    || !end_angle_rad.is_finite()
                    || (end_angle_rad - start_angle_rad).abs() <= 1e-9
                {
                    return Err(DxfError::MutationError(
                        "CreateArc angles must be finite and distinct".into(),
                    ));
                }
                ensure_non_empty(layer, "CreateArc.layer")?;
            }
            Self::CreateLwPolyline {
                vertices,
                layer,
                elevation_m,
                ..
            } => {
                if vertices.len() < 2 {
                    return Err(DxfError::MutationError(
                        "CreateLwPolyline requires at least 2 vertices".into(),
                    ));
                }
                if !elevation_m.is_finite() {
                    return Err(DxfError::MutationError(
                        "CreateLwPolyline.elevation_m must be finite".into(),
                    ));
                }
                for v in vertices {
                    if !v.x_m.is_finite() || !v.y_m.is_finite() || !v.bulge.is_finite() {
                        return Err(DxfError::MutationError(
                            "CreateLwPolyline vertex values must be finite".into(),
                        ));
                    }
                }
                ensure_non_empty(layer, "CreateLwPolyline.layer")?;
            }
            Self::InsertBlock {
                block_name,
                insertion_point_m,
                scale,
                rotation_deg,
                layer,
                ..
            } => {
                ensure_non_empty(block_name, "InsertBlock.block_name")?;
                ensure_finite_pt3(insertion_point_m, "InsertBlock.insertion_point_m")?;
                ensure_finite_pt3(scale, "InsertBlock.scale")?;
                if scale.iter().any(|s| s.abs() <= 1e-9) {
                    return Err(DxfError::MutationError(
                        "InsertBlock scale factors cannot be zero".into(),
                    ));
                }
                if !rotation_deg.is_finite() {
                    return Err(DxfError::MutationError(
                        "InsertBlock.rotation_deg must be finite".into(),
                    ));
                }
                ensure_non_empty(layer, "InsertBlock.layer")?;
            }
            Self::CreateText {
                value,
                location_m,
                height_m,
                rotation_deg,
                layer,
                ..
            } => {
                ensure_non_empty(value, "CreateText.value")?;
                ensure_finite_pt3(location_m, "CreateText.location_m")?;
                ensure_positive_finite(*height_m, "CreateText.height_m")?;
                if !rotation_deg.is_finite() {
                    return Err(DxfError::MutationError(
                        "CreateText.rotation_deg must be finite".into(),
                    ));
                }
                ensure_non_empty(layer, "CreateText.layer")?;
            }
            Self::CreateDimension {
                subtype,
                point1_m,
                point2_m,
                text_mid_point_m,
                layer,
                ..
            } => {
                ensure_finite_pt3(point1_m, "CreateDimension.point1_m")?;
                ensure_finite_pt3(point2_m, "CreateDimension.point2_m")?;
                ensure_finite_pt3(text_mid_point_m, "CreateDimension.text_mid_point_m")?;
                ensure_non_empty(layer, "CreateDimension.layer")?;
                if !matches!(
                    subtype,
                    DxfDimensionSubtype::LinearOrAligned | DxfDimensionSubtype::Radial
                ) {
                    return Err(DxfError::MutationError(format!(
                        "headless DXF CreateDimension supports LinearOrAligned and Radial; got {subtype:?}"
                    )));
                }
                let d = ((point2_m[0] - point1_m[0]).powi(2)
                    + (point2_m[1] - point1_m[1]).powi(2)
                    + (point2_m[2] - point1_m[2]).powi(2))
                .sqrt();
                if d <= 1e-9 {
                    return Err(DxfError::MutationError(
                        "CreateDimension points must be distinct".into(),
                    ));
                }
            }
            Self::Move { handles, delta_m }
            | Self::Copy {
                handles, delta_m, ..
            } => {
                ensure_handles_non_empty(handles, "Move/Copy.handles")?;
                ensure_finite_pt3(delta_m, "Move/Copy.delta_m")?;
            }
            Self::Rotate {
                handles,
                base_point_m,
                angle_deg,
            } => {
                ensure_handles_non_empty(handles, "Rotate.handles")?;
                ensure_finite_pt3(base_point_m, "Rotate.base_point_m")?;
                if !angle_deg.is_finite() {
                    return Err(DxfError::MutationError(
                        "Rotate.angle_deg must be finite".into(),
                    ));
                }
            }
            Self::Scale {
                handles,
                base_point_m,
                factor,
            } => {
                ensure_handles_non_empty(handles, "Scale.handles")?;
                ensure_finite_pt3(base_point_m, "Scale.base_point_m")?;
                ensure_positive_finite(*factor, "Scale.factor")?;
            }
            Self::Mirror {
                handles,
                axis_p1_m,
                axis_p2_m,
                ..
            } => {
                ensure_handles_non_empty(handles, "Mirror.handles")?;
                ensure_finite_pt3(axis_p1_m, "Mirror.axis_p1_m")?;
                ensure_finite_pt3(axis_p2_m, "Mirror.axis_p2_m")?;
                let d = ((axis_p2_m[0] - axis_p1_m[0]).powi(2)
                    + (axis_p2_m[1] - axis_p1_m[1]).powi(2))
                .sqrt();
                if d <= 1e-9 {
                    return Err(DxfError::MutationError(
                        "Mirror axis XY endpoints must be distinct".into(),
                    ));
                }
            }
            Self::Offset {
                handles,
                distance_m,
                side_point_m,
            } => {
                ensure_handles_non_empty(handles, "Offset.handles")?;
                if !distance_m.is_finite() || distance_m.abs() <= 1e-9 {
                    return Err(DxfError::MutationError(
                        "Offset.distance_m must be finite and non-zero".into(),
                    ));
                }
                if let Some(sp) = side_point_m {
                    ensure_finite_pt3(sp, "Offset.side_point_m")?;
                }
            }
            Self::Erase { handles } => {
                ensure_handles_non_empty(handles, "Erase.handles")?;
            }
            Self::SetProperties {
                handles,
                target_layer,
                color_index,
            } => {
                ensure_handles_non_empty(handles, "SetProperties.handles")?;
                if target_layer.is_none() && color_index.is_none() {
                    return Err(DxfError::MutationError(
                        "SetProperties requires target_layer and/or color_index".into(),
                    ));
                }
                if let Some(ref l) = target_layer {
                    ensure_non_empty(l, "SetProperties.target_layer")?;
                }
                if let Some(c) = color_index {
                    if *c <= 0 || *c > 255 {
                        return Err(DxfError::MutationError(format!(
                            "SetProperties.color_index must be 1..=255, got {c}"
                        )));
                    }
                }
            }
            Self::CreatePointOrDivide {
                points_m,
                along_curve_handle,
                equal_segments,
                spacing_m,
                layer,
                ..
            } => {
                ensure_non_empty(layer, "CreatePointOrDivide.layer")?;
                if let Some(pts) = points_m {
                    if pts.is_empty() {
                        return Err(DxfError::MutationError(
                            "CreatePointOrDivide.points_m cannot be empty when supplied".into(),
                        ));
                    }
                    for p in pts {
                        ensure_finite_pt3(p, "CreatePointOrDivide.points_m")?;
                    }
                } else if let Some(ref ch) = along_curve_handle {
                    ensure_non_empty(ch, "CreatePointOrDivide.along_curve_handle")?;
                    match (equal_segments, spacing_m) {
                        (Some(n), _) if *n >= 2 => {}
                        (_, Some(s)) if s.is_finite() && *s > 0.0 => {}
                        _ => {
                            return Err(DxfError::MutationError(
                                "CreatePointOrDivide with along_curve_handle requires equal_segments >= 2 or positive spacing_m".into(),
                            ));
                        }
                    }
                } else {
                    return Err(DxfError::MutationError(
                        "CreatePointOrDivide requires points_m or along_curve_handle".into(),
                    ));
                }
            }
            Self::CreateEllipse {
                center_m,
                major_axis_m,
                radius_ratio,
                layer,
                ..
            } => {
                ensure_finite_pt3(center_m, "CreateEllipse.center_m")?;
                ensure_finite_pt3(major_axis_m, "CreateEllipse.major_axis_m")?;
                ensure_non_empty(layer, "CreateEllipse.layer")?;
                let maj_len = (major_axis_m[0].powi(2) + major_axis_m[1].powi(2)).sqrt();
                if maj_len <= 1e-9 {
                    return Err(DxfError::MutationError(
                        "CreateEllipse.major_axis_m XY length must be > 0".into(),
                    ));
                }
                if !radius_ratio.is_finite() || *radius_ratio <= 0.0 || *radius_ratio > 1.0 {
                    return Err(DxfError::MutationError(format!(
                        "CreateEllipse.radius_ratio must be in (0.0, 1.0], got {radius_ratio}"
                    )));
                }
            }
            Self::CreateSpline {
                fit_points_m,
                control_points_m,
                degree,
                layer,
                ..
            } => {
                ensure_non_empty(layer, "CreateSpline.layer")?;
                let deg = degree.unwrap_or(3);
                if !(1..=11).contains(&deg) {
                    return Err(DxfError::MutationError(format!(
                        "CreateSpline.degree must be in 1..=11, got {deg}"
                    )));
                }
                let has_fit = fit_points_m.as_ref().is_some_and(|v| v.len() >= 2);
                let has_ctrl = control_points_m.as_ref().is_some_and(|v| v.len() >= 2);
                if !has_fit && !has_ctrl {
                    return Err(DxfError::MutationError(
                        "CreateSpline requires at least 2 fit_points_m or control_points_m".into(),
                    ));
                }
                if let Some(fps) = fit_points_m {
                    for p in fps {
                        ensure_finite_pt3(p, "CreateSpline.fit_points_m")?;
                    }
                }
                if let Some(cps) = control_points_m {
                    for p in cps {
                        ensure_finite_pt3(p, "CreateSpline.control_points_m")?;
                    }
                }
            }
            Self::CreateRayOrXline {
                sub_kind,
                base_point_m,
                direction_vector,
                angle_deg,
                layer,
                ..
            } => {
                if !matches!(sub_kind.as_str(), "ray" | "xline") {
                    return Err(DxfError::MutationError(format!(
                        "CreateRayOrXline.sub_kind must be 'ray' or 'xline', got '{sub_kind}'"
                    )));
                }
                ensure_finite_pt3(base_point_m, "CreateRayOrXline.base_point_m")?;
                ensure_non_empty(layer, "CreateRayOrXline.layer")?;
                if let Some(dv) = direction_vector {
                    ensure_finite_pt3(dv, "CreateRayOrXline.direction_vector")?;
                    if dv[0].hypot(dv[1]) <= 1e-9 {
                        return Err(DxfError::MutationError(
                            "CreateRayOrXline.direction_vector must be non-zero in XY".into(),
                        ));
                    }
                } else if angle_deg.is_none_or(|a| !a.is_finite()) {
                    return Err(DxfError::MutationError(
                        "CreateRayOrXline requires finite direction_vector or angle_deg".into(),
                    ));
                }
            }
            Self::CreateDonutOrSolid2d {
                sub_kind,
                center_m,
                inner_diameter_m,
                outer_diameter_m,
                corners_m,
                layer,
                ..
            } => {
                ensure_non_empty(layer, "CreateDonutOrSolid2d.layer")?;
                match sub_kind.as_str() {
                    "donut" => {
                        let c = center_m.as_ref().ok_or_else(|| {
                            DxfError::MutationError("donut requires center_m".into())
                        })?;
                        ensure_finite_pt3(c, "CreateDonutOrSolid2d.center_m")?;
                        let inner = inner_diameter_m.unwrap_or(0.0);
                        let outer = outer_diameter_m.unwrap_or(0.0);
                        if !inner.is_finite()
                            || !outer.is_finite()
                            || inner < 0.0
                            || outer <= 0.0
                            || inner >= outer
                        {
                            return Err(DxfError::MutationError(format!(
                                "donut requires 0 <= inner_diameter_m ({inner}) < outer_diameter_m ({outer})"
                            )));
                        }
                    }
                    "solid2d" => {
                        let cs = corners_m.as_ref().ok_or_else(|| {
                            DxfError::MutationError("solid2d requires corners_m".into())
                        })?;
                        if !(3..=4).contains(&cs.len()) {
                            return Err(DxfError::MutationError(
                                "solid2d requires 3 or 4 corners_m".into(),
                            ));
                        }
                        for p in cs {
                            ensure_finite_pt3(p, "CreateDonutOrSolid2d.corners_m")?;
                        }
                    }
                    _ => {
                        return Err(DxfError::MutationError(format!(
                            "CreateDonutOrSolid2d.sub_kind must be 'donut' or 'solid2d', got '{sub_kind}'"
                        )));
                    }
                }
            }
            Self::CreateRegion2d { .. } => {
                return Err(DxfError::MutationError(
                    "create_region_2d requires LIVE_AUTOCAD_DOTNET (AutoCAD Region.CreateFromCurves ACIS kernel) and is unsupported in headless DXF".into(),
                ));
            }
            Self::TrimCurves {
                handles,
                cutting_edge_handles,
                pick_point_m,
            } => {
                ensure_handles_non_empty(handles, "TrimCurves.handles")?;
                ensure_handles_non_empty(cutting_edge_handles, "TrimCurves.cutting_edge_handles")?;
                ensure_finite_pt3(pick_point_m, "TrimCurves.pick_point_m")?;
            }
            Self::ExtendCurves {
                handles,
                boundary_edge_handles,
                pick_point_m,
                ..
            } => {
                ensure_handles_non_empty(handles, "ExtendCurves.handles")?;
                ensure_handles_non_empty(
                    boundary_edge_handles,
                    "ExtendCurves.boundary_edge_handles",
                )?;
                if let Some(p) = pick_point_m {
                    ensure_finite_pt3(p, "ExtendCurves.pick_point_m")?;
                }
            }
            Self::FilletCurves {
                handles,
                second_handle,
                radius_m,
                ..
            } => {
                ensure_handles_non_empty(handles, "FilletCurves.handles")?;
                if !radius_m.is_finite() || *radius_m < 0.0 {
                    return Err(DxfError::MutationError(format!(
                        "FilletCurves.radius_m must be finite and >= 0, got {radius_m}"
                    )));
                }
                if handles.len() > 2 || (handles.len() == 2 && second_handle.is_some()) {
                    return Err(DxfError::MutationError(
                        "FilletCurves accepts 1 polyline handle or 2 line handles".into(),
                    ));
                }
            }
            Self::ChamferCurves {
                handles,
                distance_1_m,
                distance_2_m,
                ..
            } => {
                ensure_handles_non_empty(handles, "ChamferCurves.handles")?;
                if !distance_1_m.is_finite()
                    || !distance_2_m.is_finite()
                    || *distance_1_m < 0.0
                    || *distance_2_m < 0.0
                {
                    return Err(DxfError::MutationError(
                        "ChamferCurves distances must be finite and >= 0".into(),
                    ));
                }
            }
            Self::JoinCurves {
                handles,
                fuzz_tolerance_m,
                ..
            } => {
                ensure_handles_non_empty(handles, "JoinCurves.handles")?;
                if let Some(ft) = fuzz_tolerance_m {
                    if !ft.is_finite() || *ft < 0.0 {
                        return Err(DxfError::MutationError(
                            "JoinCurves.fuzz_tolerance_m must be finite and >= 0".into(),
                        ));
                    }
                }
            }
            Self::BreakOrSplitCurve {
                handles,
                point_1_m,
                point_2_m,
            } => {
                ensure_handles_non_empty(handles, "BreakOrSplitCurve.handles")?;
                ensure_finite_pt3(point_1_m, "BreakOrSplitCurve.point_1_m")?;
                if let Some(p2) = point_2_m {
                    ensure_finite_pt3(p2, "BreakOrSplitCurve.point_2_m")?;
                }
            }
            Self::ExplodeEntities { handles, .. } => {
                ensure_handles_non_empty(handles, "ExplodeEntities.handles")?;
            }
            Self::PolylineEditVertices {
                handles,
                sub_action,
                point_1_m,
                simplify_tolerance_m,
                constant_width_m,
                ..
            } => {
                ensure_handles_non_empty(handles, "PolylineEditVertices.handles")?;
                if !matches!(
                    sub_action.as_str(),
                    "replace_vertices"
                        | "insert_vertex"
                        | "remove_vertex"
                        | "move_vertex"
                        | "set_closed"
                        | "reverse"
                        | "simplify"
                        | "set_constant_width"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "unsupported PolylineEditVertices sub_action '{sub_action}'"
                    )));
                }
                if let Some(p) = point_1_m {
                    ensure_finite_pt3(p, "PolylineEditVertices.point_1_m")?;
                }
                if let Some(st) = simplify_tolerance_m {
                    ensure_positive_finite(*st, "PolylineEditVertices.simplify_tolerance_m")?;
                }
                if let Some(cw) = constant_width_m {
                    if !cw.is_finite() || *cw < 0.0 {
                        return Err(DxfError::MutationError(
                            "constant_width_m must be >= 0".into(),
                        ));
                    }
                }
            }
            Self::ArrayEntities {
                handles,
                array_kind,
                rows,
                columns,
                item_count,
                ..
            } => {
                ensure_handles_non_empty(handles, "ArrayEntities.handles")?;
                match array_kind.as_str() {
                    "rectangular" => {
                        let r = rows.unwrap_or(1);
                        let c = columns.unwrap_or(1);
                        if r == 0 || c == 0 || r * c < 2 || r * c > 5000 {
                            return Err(DxfError::MutationError(
                                "rectangular ArrayEntities requires 2 <= rows * columns <= 5000"
                                    .into(),
                            ));
                        }
                    }
                    "polar" => {
                        let n = item_count.unwrap_or(0);
                        if !(2..=5000).contains(&n) {
                            return Err(DxfError::MutationError(
                                "polar ArrayEntities requires 2 <= item_count <= 5000".into(),
                            ));
                        }
                    }
                    _ => {
                        return Err(DxfError::MutationError(format!(
                            "ArrayEntities.array_kind must be 'rectangular' or 'polar', got '{array_kind}'"
                        )));
                    }
                }
            }
            Self::OverkillAndSnapEndpoints {
                handles,
                tolerance_m,
                max_snap_gap_m,
                ..
            } => {
                if let Some(hs) = handles {
                    ensure_handles_non_empty(hs, "OverkillAndSnapEndpoints.handles")?;
                }
                if let Some(t) = tolerance_m {
                    ensure_positive_finite(*t, "OverkillAndSnapEndpoints.tolerance_m")?;
                }
                if let Some(g) = max_snap_gap_m {
                    ensure_positive_finite(*g, "OverkillAndSnapEndpoints.max_snap_gap_m")?;
                }
            }
            Self::UnitsAndLimitsConfigure {
                insunits,
                measurement_system,
                linear_display_format,
                linear_precision,
                angular_display_format,
                angular_precision,
                limits_min_m,
                limits_max_m,
                ..
            } => {
                if let Some(ref u) = insunits {
                    parse_insunits_str(u)?;
                }
                if let Some(ref m) = measurement_system {
                    if !matches!(m.as_str(), "Metric" | "Imperial") {
                        return Err(DxfError::MutationError(
                            "measurement_system must be 'Metric' or 'Imperial'".into(),
                        ));
                    }
                }
                if let Some(f) = linear_display_format {
                    if !(1..=5).contains(f) {
                        return Err(DxfError::MutationError(
                            "linear_display_format must be in 1..=5".into(),
                        ));
                    }
                }
                if let Some(p) = linear_precision {
                    if !(0..=8).contains(p) {
                        return Err(DxfError::MutationError(
                            "linear_precision must be in 0..=8".into(),
                        ));
                    }
                }
                if let Some(f) = angular_display_format {
                    if !(0..=4).contains(f) {
                        return Err(DxfError::MutationError(
                            "angular_display_format must be in 0..=4".into(),
                        ));
                    }
                }
                if let Some(p) = angular_precision {
                    if !(0..=8).contains(p) {
                        return Err(DxfError::MutationError(
                            "angular_precision must be in 0..=8".into(),
                        ));
                    }
                }
                if let Some(mn) = limits_min_m {
                    if mn.iter().any(|v| !v.is_finite()) {
                        return Err(DxfError::MutationError(
                            "limits_min_m must contain finite coordinates".into(),
                        ));
                    }
                }
                if let Some(mx) = limits_max_m {
                    if mx.iter().any(|v| !v.is_finite()) {
                        return Err(DxfError::MutationError(
                            "limits_max_m must contain finite coordinates".into(),
                        ));
                    }
                }
                if let (Some(mn), Some(mx)) = (limits_min_m, limits_max_m) {
                    if mn[0] >= mx[0] || mn[1] >= mx[1] {
                        return Err(DxfError::MutationError(
                            "limits_min_m must be strictly less than limits_max_m in X and Y"
                                .into(),
                        ));
                    }
                }
            }
            Self::SysvarsSet { updates } => {
                if updates.is_empty() {
                    return Err(DxfError::MutationError(
                        "SysvarsSet requires at least one whitelisted sysvar update".into(),
                    ));
                }
                for (k, v) in updates {
                    validate_allowed_sysvar_update(k, v)?;
                }
            }
            Self::LayerRename { old_name, new_name } => {
                validate_symbol_name(old_name, "LayerRename.old_name")?;
                validate_symbol_name(new_name, "LayerRename.new_name")?;
                if is_protected_layer(old_name) {
                    return Err(DxfError::MutationError(format!(
                        "ERR_PROTECTED_LAYER: layer '{old_name}' cannot be renamed"
                    )));
                }
                if old_name.eq_ignore_ascii_case(new_name) {
                    return Err(DxfError::MutationError(
                        "LayerRename old_name and new_name must differ".into(),
                    ));
                }
            }
            Self::LayerMerge {
                source_layers,
                target_layer,
                ..
            } => {
                if source_layers.is_empty() {
                    return Err(DxfError::MutationError(
                        "LayerMerge requires non-empty source_layers".into(),
                    ));
                }
                validate_symbol_name(target_layer, "LayerMerge.target_layer")?;
                for src in source_layers {
                    validate_symbol_name(src, "LayerMerge.source_layers[]")?;
                    if is_protected_layer(src) {
                        return Err(DxfError::MutationError(format!(
                            "ERR_PROTECTED_LAYER: layer '{src}' cannot be merged"
                        )));
                    }
                    if src.eq_ignore_ascii_case(target_layer) {
                        return Err(DxfError::MutationError(
                            "LayerMerge source_layers cannot contain target_layer".into(),
                        ));
                    }
                }
            }
            Self::LayerCloneAndSetCurrent {
                sub_action,
                target_layer,
                source_layer,
                ..
            } => {
                if !matches!(
                    sub_action.as_str(),
                    "clone_layer" | "set_current" | "delete_empty"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "LayerCloneAndSetCurrent.sub_action must be clone_layer, set_current, or delete_empty; got '{sub_action}'"
                    )));
                }
                validate_symbol_name(target_layer, "LayerCloneAndSetCurrent.target_layer")?;
                if sub_action == "clone_layer" {
                    validate_symbol_name(
                        source_layer.as_deref().unwrap_or(""),
                        "LayerCloneAndSetCurrent.source_layer",
                    )?;
                }
                if sub_action == "delete_empty" && is_protected_layer(target_layer) {
                    return Err(DxfError::MutationError(format!(
                        "ERR_PROTECTED_LAYER: layer '{target_layer}' cannot be deleted"
                    )));
                }
            }
            Self::LayerStateManage {
                state_action,
                state_name,
                ..
            } => {
                if !matches!(
                    state_action.as_str(),
                    "list" | "save" | "restore" | "delete"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "LayerStateManage.state_action must be list, save, restore, or delete; got '{state_action}'"
                    )));
                }
                if state_action != "list" {
                    validate_symbol_name(
                        state_name.as_deref().unwrap_or(""),
                        "LayerStateManage.state_name",
                    )?;
                }
            }
            Self::LinetypeLoadAndList {
                linetypes_to_load,
                list_only,
                ..
            } => {
                if !list_only.unwrap_or(false) && linetypes_to_load.is_empty() {
                    return Err(DxfError::MutationError(
                        "LinetypeLoadAndList requires linetypes_to_load or list_only=true".into(),
                    ));
                }
            }
            Self::TextstyleManage {
                style_action,
                style_name,
                fixed_height_m,
                width_factor,
                oblique_angle_deg,
                ..
            } => {
                if !matches!(
                    style_action.as_str(),
                    "list" | "create_or_update" | "set_current"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "TextstyleManage.style_action must be list, create_or_update, or set_current; got '{style_action}'"
                    )));
                }
                if style_action != "list" {
                    validate_symbol_name(
                        style_name.as_deref().unwrap_or(""),
                        "TextstyleManage.style_name",
                    )?;
                }
                if let Some(fh) = fixed_height_m {
                    if !fh.is_finite() || *fh < 0.0 {
                        return Err(DxfError::MutationError(
                            "TextstyleManage.fixed_height_m must be finite and >= 0".into(),
                        ));
                    }
                }
                if let Some(wf) = width_factor {
                    if !wf.is_finite() || !(0.1..=10.0).contains(wf) {
                        return Err(DxfError::MutationError(
                            "TextstyleManage.width_factor must be finite in 0.1..=10.0".into(),
                        ));
                    }
                }
                if let Some(oa) = oblique_angle_deg {
                    if !oa.is_finite() {
                        return Err(DxfError::MutationError(
                            "TextstyleManage.oblique_angle_deg must be finite".into(),
                        ));
                    }
                }
            }
            Self::DimstyleAndTablestyleManage {
                style_kind,
                style_action,
                style_name,
                overall_scale,
                text_height_m,
                arrow_size_m,
                linear_scale_factor,
                decimal_places,
                ..
            } => {
                if !matches!(
                    style_kind.as_str(),
                    "dimstyle" | "mleaderstyle" | "tablestyle"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "DimstyleAndTablestyleManage.style_kind must be dimstyle, mleaderstyle, or tablestyle; got '{style_kind}'"
                    )));
                }
                if !matches!(
                    style_action.as_str(),
                    "list" | "create_or_update" | "set_current"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "DimstyleAndTablestyleManage.style_action must be list, create_or_update, or set_current; got '{style_action}'"
                    )));
                }
                if style_action != "list" {
                    validate_symbol_name(
                        style_name.as_deref().unwrap_or(""),
                        "DimstyleAndTablestyleManage.style_name",
                    )?;
                }
                if let Some(s) = overall_scale {
                    ensure_positive_finite(*s, "DimstyleAndTablestyleManage.overall_scale")?;
                }
                if let Some(th) = text_height_m {
                    ensure_positive_finite(*th, "DimstyleAndTablestyleManage.text_height_m")?;
                }
                if let Some(a) = arrow_size_m {
                    if !a.is_finite() || *a < 0.0 {
                        return Err(DxfError::MutationError(
                            "DimstyleAndTablestyleManage.arrow_size_m must be finite and >= 0"
                                .into(),
                        ));
                    }
                }
                if let Some(lsf) = linear_scale_factor {
                    ensure_positive_finite(
                        *lsf,
                        "DimstyleAndTablestyleManage.linear_scale_factor",
                    )?;
                }
                if let Some(dp) = decimal_places {
                    if !(0..=8).contains(dp) {
                        return Err(DxfError::MutationError(
                            "DimstyleAndTablestyleManage.decimal_places must be in 0..=8".into(),
                        ));
                    }
                }
            }
            Self::BlockDefine {
                block_name,
                base_point_m,
                source_handles,
                inline_entities,
                attribute_definitions,
                ..
            } => {
                validate_symbol_name(block_name, "BlockDefine.block_name")?;
                if let Some(bp) = base_point_m {
                    ensure_finite_pt3(bp, "BlockDefine.base_point_m")?;
                }
                let has_src = source_handles.as_ref().is_some_and(|v| !v.is_empty());
                let has_inline = inline_entities.as_ref().is_some_and(|v| !v.is_empty());
                let has_attdef = attribute_definitions
                    .as_ref()
                    .is_some_and(|v| !v.is_empty());
                if !has_src && !has_inline && !has_attdef {
                    return Err(DxfError::MutationError(
                        "BlockDefine requires source_handles, inline_entities, or attribute_definitions".into(),
                    ));
                }
                if let Some(ref hs) = source_handles {
                    ensure_handles_non_empty(hs, "BlockDefine.source_handles")?;
                }
                if let Some(ref inlines) = inline_entities {
                    for ie in inlines {
                        if matches!(
                            ie,
                            Self::InsertBlock {
                                block_name: child_b,
                                ..
                            } if child_b.eq_ignore_ascii_case(block_name)
                        ) {
                            return Err(DxfError::CyclicBlockReference {
                                cycle_path: vec![block_name.clone(), block_name.clone()],
                            });
                        }
                        ie.validate()?;
                    }
                }
                if let Some(ref ads) = attribute_definitions {
                    for ad in ads {
                        validate_symbol_name(&ad.tag, "BlockDefine.attribute_definitions[].tag")?;
                        ensure_finite_pt3(
                            &ad.position_m,
                            "BlockDefine.attribute_definitions[].position_m",
                        )?;
                        ensure_positive_finite(
                            ad.height_m,
                            "BlockDefine.attribute_definitions[].height_m",
                        )?;
                    }
                }
            }
            Self::BlockRenameOrReplace {
                sub_action,
                old_block_name,
                new_block_name,
                ..
            } => {
                if !matches!(
                    sub_action.as_str(),
                    "rename_definition" | "replace_references"
                ) {
                    return Err(DxfError::MutationError(
                        "BlockRenameOrReplace.sub_action must be rename_definition or replace_references".into(),
                    ));
                }
                validate_symbol_name(old_block_name, "BlockRenameOrReplace.old_block_name")?;
                validate_symbol_name(new_block_name, "BlockRenameOrReplace.new_block_name")?;
            }
            Self::BlockAttributeEditOrSync {
                updates,
                attsync_block_names,
                ..
            } => {
                let has_updates = updates.as_ref().is_some_and(|v| !v.is_empty());
                let has_sync = attsync_block_names.as_ref().is_some_and(|v| !v.is_empty());
                if !has_updates && !has_sync {
                    return Err(DxfError::MutationError(
                        "BlockAttributeEditOrSync requires updates or attsync_block_names".into(),
                    ));
                }
                if let Some(ref ups) = updates {
                    for u in ups {
                        ensure_non_empty(&u.handle, "BlockAttributeEditOrSync.updates[].handle")?;
                    }
                }
            }
            Self::WblockExport {
                block_name,
                source_handles,
                base_point_m,
                target_file_path,
                ..
            } => {
                ensure_non_empty(target_file_path, "WblockExport.target_file_path")?;
                if target_file_path.to_ascii_lowercase().ends_with(".dwg") {
                    return Err(DxfError::MutationError(
                        "wblock_export to binary .dwg requires LIVE_AUTOCAD_DOTNET; headless DXF supports .dxf targets only".into(),
                    ));
                }
                let has_block = block_name.as_ref().is_some_and(|s| !s.trim().is_empty());
                let has_handles = source_handles.as_ref().is_some_and(|v| !v.is_empty());
                if !has_block && !has_handles {
                    return Err(DxfError::MutationError(
                        "WblockExport requires block_name or source_handles".into(),
                    ));
                }
                if let Some(bp) = base_point_m {
                    ensure_finite_pt3(bp, "WblockExport.base_point_m")?;
                }
            }
            Self::XrefAttachOrDetach { .. } | Self::XrefReloadUnloadRepath { .. } => {
                return Err(DxfError::MutationError(
                    "external XREF operations require LIVE_AUTOCAD_DOTNET and cannot run in headless DXF".into(),
                ));
            }
            Self::ModifyWhere { set_action, .. } => {
                if set_action.target_layer.is_none()
                    && set_action.color_index.is_none()
                    && !set_action.reset_bylayer.unwrap_or(false)
                    && set_action.linetype.is_none()
                    && set_action.lineweight.is_none()
                    && !set_action.erase.unwrap_or(false)
                {
                    return Err(DxfError::MutationError(
                        "ModifyWhere.set_action must specify at least one mutation (target_layer, color_index, reset_bylayer, linetype, lineweight, or erase)".into(),
                    ));
                }
                if let Some(c) = set_action.color_index {
                    if !(1..=255).contains(&c) {
                        return Err(DxfError::MutationError(format!(
                            "ModifyWhere color_index must be 1..=255, got {c}"
                        )));
                    }
                }
                if let Some(lw) = set_action.lineweight {
                    if !is_valid_dxf_lineweight(lw) {
                        return Err(DxfError::MutationError(format!(
                            "ModifyWhere invalid lineweight {lw}"
                        )));
                    }
                }
            }
            Self::CreateWipeout {
                vertices_m, layer, ..
            } => {
                ensure_non_empty(layer, "CreateWipeout.layer")?;
                if vertices_m.len() < 3 {
                    return Err(DxfError::MutationError(
                        "CreateWipeout requires at least 3 vertices".into(),
                    ));
                }
                for v in vertices_m {
                    if !v[0].is_finite() || !v[1].is_finite() {
                        return Err(DxfError::MutationError(
                            "CreateWipeout vertices must be finite".into(),
                        ));
                    }
                }
            }
            Self::CreateRevisionCloud {
                boundary_vertices_m,
                arc_chord_length_m,
                tag_position_m,
                layer,
                ..
            } => {
                ensure_non_empty(layer, "CreateRevisionCloud.layer")?;
                ensure_positive_finite(
                    *arc_chord_length_m,
                    "CreateRevisionCloud.arc_chord_length_m",
                )?;
                if boundary_vertices_m.len() < 3 {
                    return Err(DxfError::MutationError(
                        "CreateRevisionCloud requires at least 3 boundary_vertices_m".into(),
                    ));
                }
                if let Some(tp) = tag_position_m {
                    ensure_finite_pt3(tp, "CreateRevisionCloud.tag_position_m")?;
                }
                let pts: Vec<Pt2> = boundary_vertices_m
                    .iter()
                    .map(|p| Pt2::new(p[0], p[1]))
                    .collect::<Result<_, _>>()
                    .map_err(|e| DxfError::MutationError(e.to_string()))?;
                let _ = generate_revision_cloud_vertices_2d(&pts, *arc_chord_length_m)
                    .map_err(|e| DxfError::MutationError(e.to_string()))?;
            }
            Self::TextReplaceAndNormalize {
                find_pattern,
                strip_mtext_inline_formatting,
                trim_whitespace,
                ..
            } => {
                let has_find = find_pattern.as_ref().is_some_and(|p| !p.is_empty());
                let does_norm = strip_mtext_inline_formatting.unwrap_or(false)
                    || trim_whitespace.unwrap_or(false);
                if !has_find && !does_norm {
                    return Err(DxfError::MutationError(
                        "TextReplaceAndNormalize requires find_pattern or normalization flag"
                            .into(),
                    ));
                }
            }
            Self::TextEditAndMask {
                handles,
                text_height_m,
                rotation_deg,
                width_m,
                background_scale_factor,
                ..
            } => {
                ensure_handles_non_empty(handles, "TextEditAndMask.handles")?;
                if let Some(th) = text_height_m {
                    ensure_positive_finite(*th, "TextEditAndMask.text_height_m")?;
                }
                if let Some(r) = rotation_deg {
                    if !r.is_finite() {
                        return Err(DxfError::MutationError(
                            "TextEditAndMask.rotation_deg must be finite".into(),
                        ));
                    }
                }
                if let Some(w) = width_m {
                    if !w.is_finite() || *w < 0.0 {
                        return Err(DxfError::MutationError(
                            "TextEditAndMask.width_m must be finite and >= 0".into(),
                        ));
                    }
                }
                if let Some(bs) = background_scale_factor {
                    if !bs.is_finite() || !(1.0..=5.0).contains(bs) {
                        return Err(DxfError::MutationError(
                            "TextEditAndMask.background_scale_factor must be in 1.0..=5.0".into(),
                        ));
                    }
                }
            }
            Self::CreateDimensionExtended {
                dimension_subtype,
                point_1_m,
                point_2_m,
                vertex_or_origin_m,
                line_2_start_m,
                line_2_end_m,
                arc_line_point_m,
                layer,
                ..
            } => {
                ensure_non_empty(layer, "CreateDimensionExtended.layer")?;
                ensure_finite_pt3(point_1_m, "CreateDimensionExtended.point_1_m")?;
                ensure_finite_pt3(arc_line_point_m, "CreateDimensionExtended.arc_line_point_m")?;
                if dimension_subtype == "arc_length" {
                    return Err(DxfError::MutationError(
                        "CreateDimensionExtended with subtype 'arc_length' (ArcDimension) requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF".into(),
                    ));
                }
                match dimension_subtype.as_str() {
                    "angular_3point" => {
                        let v = vertex_or_origin_m.ok_or_else(|| {
                            DxfError::MutationError(
                                "angular_3point requires vertex_or_origin_m".into(),
                            )
                        })?;
                        let p2 = point_2_m.ok_or_else(|| {
                            DxfError::MutationError("angular_3point requires point_2_m".into())
                        })?;
                        ensure_finite_pt3(&v, "vertex_or_origin_m")?;
                        ensure_finite_pt3(&p2, "point_2_m")?;
                    }
                    "angular_2line" => {
                        let p2 = point_2_m.ok_or_else(|| {
                            DxfError::MutationError(
                                "angular_2line requires point_2_m (line 1 end)".into(),
                            )
                        })?;
                        let l2s = line_2_start_m.ok_or_else(|| {
                            DxfError::MutationError("angular_2line requires line_2_start_m".into())
                        })?;
                        let l2e = line_2_end_m.ok_or_else(|| {
                            DxfError::MutationError("angular_2line requires line_2_end_m".into())
                        })?;
                        ensure_finite_pt3(&p2, "point_2_m")?;
                        ensure_finite_pt3(&l2s, "line_2_start_m")?;
                        ensure_finite_pt3(&l2e, "line_2_end_m")?;
                    }
                    "ordinate_x" | "ordinate_y" => {
                        if let Some(org) = vertex_or_origin_m {
                            ensure_finite_pt3(org, "vertex_or_origin_m")?;
                        }
                    }
                    other => {
                        return Err(DxfError::MutationError(format!(
                            "unsupported CreateDimensionExtended subtype '{other}'"
                        )));
                    }
                }
            }
            Self::CreateDimensionChainOrBaseline {
                dim_chain_mode,
                points_m,
                target_polyline_handle,
                offset_direction_angle_deg,
                first_line_offset_m,
                stack_spacing_m,
                layer,
                ..
            } => {
                ensure_non_empty(layer, "CreateDimensionChainOrBaseline.layer")?;
                if !matches!(
                    dim_chain_mode.as_str(),
                    "chain" | "baseline" | "chain_with_overall" | "polyline_exterior_auto"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "unsupported dim_chain_mode '{dim_chain_mode}'"
                    )));
                }
                if !offset_direction_angle_deg.is_finite()
                    || !first_line_offset_m.is_finite()
                    || !stack_spacing_m.is_finite()
                {
                    return Err(DxfError::MutationError(
                        "CreateDimensionChainOrBaseline numeric parameters must be finite".into(),
                    ));
                }
                if dim_chain_mode == "polyline_exterior_auto" {
                    if target_polyline_handle
                        .as_ref()
                        .is_none_or(|h| h.trim().is_empty())
                        && points_m.as_ref().is_none_or(|ps| ps.len() < 3)
                    {
                        return Err(DxfError::MutationError(
                            "polyline_exterior_auto requires target_polyline_handle or points_m"
                                .into(),
                        ));
                    }
                } else if points_m.as_ref().is_none_or(|ps| ps.len() < 3) {
                    return Err(DxfError::MutationError(
                        "CreateDimensionChainOrBaseline requires at least 3 points_m".into(),
                    ));
                }
            }
            Self::CreateLeaderOrMleader {
                sub_kind,
                arrow_points_m,
                landing_point_m,
                text_value,
                content_block_name,
                layer,
                ..
            } => {
                ensure_non_empty(layer, "CreateLeaderOrMleader.layer")?;
                if !matches!(sub_kind.as_str(), "mleader" | "leader") {
                    return Err(DxfError::MutationError(format!(
                        "CreateLeaderOrMleader sub_kind must be 'mleader' or 'leader', got '{sub_kind}'"
                    )));
                }
                if arrow_points_m.is_empty() {
                    return Err(DxfError::MutationError(
                        "CreateLeaderOrMleader requires non-empty arrow_points_m".into(),
                    ));
                }
                for p in arrow_points_m {
                    ensure_finite_pt3(p, "CreateLeaderOrMleader.arrow_points_m")?;
                }
                ensure_finite_pt3(landing_point_m, "CreateLeaderOrMleader.landing_point_m")?;
                let has_txt = text_value.as_ref().is_some_and(|t| !t.is_empty());
                let has_blk = content_block_name
                    .as_ref()
                    .is_some_and(|b| !b.trim().is_empty());
                if !has_txt && !has_blk {
                    return Err(DxfError::MutationError(
                        "CreateLeaderOrMleader requires text_value or content_block_name".into(),
                    ));
                }
            }
            Self::EditMleader { .. } => {
                return Err(DxfError::MutationError(
                    "edit_mleader requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
            Self::CreateTable {
                insertion_point_m,
                headers,
                table_rows,
                column_widths_m,
                row_height_m,
                text_height_m,
                layer,
                ..
            } => {
                ensure_non_empty(layer, "CreateTable.layer")?;
                ensure_finite_pt3(insertion_point_m, "CreateTable.insertion_point_m")?;
                if headers.is_empty() {
                    return Err(DxfError::MutationError(
                        "CreateTable requires non-empty headers".into(),
                    ));
                }
                for row in table_rows {
                    if row.len() != headers.len() {
                        return Err(DxfError::MutationError(
                            "CreateTable every row must have the same column count as headers"
                                .into(),
                        ));
                    }
                }
                if column_widths_m.len() != headers.len()
                    || column_widths_m.iter().any(|w| !w.is_finite() || *w <= 0.0)
                {
                    return Err(DxfError::MutationError(
                        "CreateTable column_widths_m must match headers length with positive values"
                            .into(),
                    ));
                }
                ensure_positive_finite(*row_height_m, "CreateTable.row_height_m")?;
                ensure_positive_finite(*text_height_m, "CreateTable.text_height_m")?;
            }
            Self::EditTableCells { .. } => {
                return Err(DxfError::MutationError(
                    "edit_table_cells requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
            Self::CreateHatch {
                outer_boundary_handles,
                pattern_name,
                pattern_scale,
                pattern_angle_deg,
                layer,
                ..
            } => {
                ensure_handles_non_empty(
                    outer_boundary_handles,
                    "CreateHatch.outer_boundary_handles",
                )?;
                ensure_non_empty(pattern_name, "CreateHatch.pattern_name")?;
                ensure_non_empty(layer, "CreateHatch.layer")?;
                if let Some(s) = pattern_scale {
                    ensure_positive_finite(*s, "CreateHatch.pattern_scale")?;
                }
                if let Some(a) = pattern_angle_deg {
                    if !a.is_finite() {
                        return Err(DxfError::MutationError(
                            "CreateHatch.pattern_angle_deg must be finite".into(),
                        ));
                    }
                }
            }
            Self::EditHatch {
                handles,
                pattern_scale,
                pattern_angle_deg,
                ..
            } => {
                ensure_handles_non_empty(handles, "EditHatch.handles")?;
                if let Some(s) = pattern_scale {
                    ensure_positive_finite(*s, "EditHatch.pattern_scale")?;
                }
                if let Some(a) = pattern_angle_deg {
                    if !a.is_finite() {
                        return Err(DxfError::MutationError(
                            "EditHatch.pattern_angle_deg must be finite".into(),
                        ));
                    }
                }
            }
            Self::HatchBoundaryReconstructOrEdit {
                handle, sub_action, ..
            } => {
                ensure_non_empty(handle, "HatchBoundaryReconstructOrEdit.handle")?;
                if !matches!(
                    sub_action.as_str(),
                    "reconstruct_boundary_entities" | "add_island_loops" | "remove_loop_at_index"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "unsupported HatchBoundaryReconstructOrEdit sub_action '{sub_action}'"
                    )));
                }
            }
            Self::BoundaryTrace {
                seed_points_m,
                target_layer,
                fuzz_tolerance_m,
                ..
            } => {
                ensure_non_empty(target_layer, "BoundaryTrace.target_layer")?;
                if seed_points_m.is_empty() {
                    return Err(DxfError::MutationError(
                        "BoundaryTrace requires non-empty seed_points_m".into(),
                    ));
                }
                for p in seed_points_m {
                    ensure_finite_pt3(p, "BoundaryTrace.seed_points_m")?;
                }
                if let Some(f) = fuzz_tolerance_m {
                    ensure_positive_finite(*f, "BoundaryTrace.fuzz_tolerance_m")?;
                }
            }
            Self::ManageDrawOrderAndFrames {
                sub_action,
                wipeout_frame_mode,
                ..
            } => {
                if !matches!(
                    sub_action.as_str(),
                    "move_to_top"
                        | "move_to_bottom"
                        | "move_above"
                        | "move_below"
                        | "standardize_hatches_back_annotations_front"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "unsupported ManageDrawOrderAndFrames sub_action '{sub_action}'"
                    )));
                }
                if let Some(m) = wipeout_frame_mode {
                    if !(0..=2).contains(m) {
                        return Err(DxfError::MutationError(format!(
                            "wipeout_frame_mode must be 0, 1, or 2; got {m}"
                        )));
                    }
                }
            }
            Self::LayoutLifecycle {
                sub_action,
                layout_name,
                target_layout_name,
                ..
            } => {
                if !matches!(
                    sub_action.as_str(),
                    "create" | "copy" | "rename" | "delete" | "set_current"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "LayoutLifecycle unsupported sub_action '{sub_action}'"
                    )));
                }
                ensure_non_empty(layout_name, "LayoutLifecycle.layout_name")?;
                if matches!(sub_action.as_str(), "copy" | "rename") {
                    let tgt = target_layout_name.as_deref().ok_or_else(|| {
                        DxfError::MutationError(format!(
                            "LayoutLifecycle {sub_action} requires target_layout_name"
                        ))
                    })?;
                    ensure_non_empty(tgt, "LayoutLifecycle.target_layout_name")?;
                    if tgt.eq_ignore_ascii_case("Model") {
                        return Err(DxfError::MutationError(
                            "ERR_PROTECTED_LAYOUT: cannot target reserved 'Model' layout".into(),
                        ));
                    }
                }
                if matches!(sub_action.as_str(), "rename" | "delete")
                    && layout_name.eq_ignore_ascii_case("Model")
                {
                    return Err(DxfError::MutationError(
                        "ERR_PROTECTED_LAYOUT: 'Model' layout cannot be renamed or deleted".into(),
                    ));
                }
            }
            Self::LayoutReorderAndPageSetup { .. } => {
                return Err(DxfError::MutationError(
                    "layout_reorder_and_page_setup requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
            Self::ViewportCreate {
                layout_name,
                paper_center_mm,
                paper_width_mm,
                paper_height_mm,
                model_view_center_m,
                standard_scale_ratio,
                custom_scale,
                twist_angle_deg,
                ..
            } => {
                ensure_non_empty(layout_name, "ViewportCreate.layout_name")?;
                if layout_name.eq_ignore_ascii_case("Model") {
                    return Err(DxfError::MutationError(
                        "ERR_INVALID_LAYOUT: viewports can only be created in PaperSpace layouts"
                            .into(),
                    ));
                }
                ensure_finite_pt2(paper_center_mm, "ViewportCreate.paper_center_mm")?;
                ensure_positive_finite(*paper_width_mm, "ViewportCreate.paper_width_mm")?;
                ensure_positive_finite(*paper_height_mm, "ViewportCreate.paper_height_mm")?;
                ensure_finite_pt2(model_view_center_m, "ViewportCreate.model_view_center_m")?;
                if let Some(a) = twist_angle_deg {
                    if !a.is_finite() {
                        return Err(DxfError::MutationError(
                            "ViewportCreate.twist_angle_deg must be finite".into(),
                        ));
                    }
                }
                let _ =
                    parse_cadx4_scale_ratio(standard_scale_ratio.as_deref(), *custom_scale, 1.0)?;
            }
            Self::ViewportInspectScaleLock {
                inspect_only,
                viewport_handle,
                standard_scale_ratio,
                custom_scale,
                model_view_center_m,
                twist_angle_deg,
                ..
            } => {
                if !inspect_only.unwrap_or(false) {
                    if let Some(ref vh) = viewport_handle {
                        ensure_non_empty(vh, "ViewportInspectScaleLock.viewport_handle")?;
                    }
                    if standard_scale_ratio.is_some() || custom_scale.is_some() {
                        let _ = parse_cadx4_scale_ratio(
                            standard_scale_ratio.as_deref(),
                            *custom_scale,
                            1.0,
                        )?;
                    }
                    if let Some(ref mc) = model_view_center_m {
                        ensure_finite_pt2(mc, "ViewportInspectScaleLock.model_view_center_m")?;
                    }
                    if let Some(a) = twist_angle_deg {
                        if !a.is_finite() {
                            return Err(DxfError::MutationError(
                                "ViewportInspectScaleLock.twist_angle_deg must be finite".into(),
                            ));
                        }
                    }
                }
            }
            Self::NamedViewManage {
                view_action,
                view_name,
                view_center_m,
                view_width_m,
                view_height_m,
                ..
            } => {
                if !matches!(
                    view_action.as_str(),
                    "list" | "save" | "restore_to_active_view" | "delete"
                ) {
                    return Err(DxfError::MutationError(format!(
                        "NamedViewManage unsupported view_action '{view_action}'"
                    )));
                }
                if view_action != "list" {
                    let vn = view_name.as_deref().ok_or_else(|| {
                        DxfError::MutationError(format!(
                            "NamedViewManage {view_action} requires view_name"
                        ))
                    })?;
                    ensure_non_empty(vn, "NamedViewManage.view_name")?;
                }
                if view_action == "save" {
                    let vc = view_center_m.ok_or_else(|| {
                        DxfError::MutationError(
                            "NamedViewManage save requires view_center_m".into(),
                        )
                    })?;
                    ensure_finite_pt2(&vc, "NamedViewManage.view_center_m")?;
                    let vw = view_width_m.ok_or_else(|| {
                        DxfError::MutationError("NamedViewManage save requires view_width_m".into())
                    })?;
                    let vh = view_height_m.ok_or_else(|| {
                        DxfError::MutationError(
                            "NamedViewManage save requires view_height_m".into(),
                        )
                    })?;
                    ensure_positive_finite(vw, "NamedViewManage.view_width_m")?;
                    ensure_positive_finite(vh, "NamedViewManage.view_height_m")?;
                }
            }
            Self::ChangeSpace {
                source_handles,
                direction,
                layout_name,
                viewport_handle,
            } => {
                ensure_handles_non_empty(source_handles, "ChangeSpace.source_handles")?;
                if !matches!(direction.as_str(), "model_to_paper" | "paper_to_model") {
                    return Err(DxfError::MutationError(format!(
                        "ChangeSpace direction must be model_to_paper or paper_to_model; got '{direction}'"
                    )));
                }
                ensure_non_empty(layout_name, "ChangeSpace.layout_name")?;
                if layout_name.eq_ignore_ascii_case("Model") {
                    return Err(DxfError::MutationError(
                        "ERR_INVALID_LAYOUT: ChangeSpace layout_name must be a PaperSpace layout"
                            .into(),
                    ));
                }
                ensure_non_empty(viewport_handle, "ChangeSpace.viewport_handle")?;
            }
            Self::BatchPlotMultiLayoutPdf { .. } => {
                return Err(DxfError::MutationError(
                    "batch_plot_multi_layout_pdf requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
        }
        Ok(())
    }
}

fn ensure_finite_pt3(p: &[f64; 3], field: &str) -> Result<(), DxfError> {
    if p.iter().any(|v| !v.is_finite()) {
        return Err(DxfError::MutationError(format!(
            "{field} contains non-finite coordinate values"
        )));
    }
    Ok(())
}

fn ensure_finite_pt2(p: &[f64; 2], field: &str) -> Result<(), DxfError> {
    if p.iter().any(|v| !v.is_finite()) {
        return Err(DxfError::MutationError(format!(
            "{field} contains non-finite coordinate values"
        )));
    }
    Ok(())
}

fn ensure_positive_finite(v: f64, field: &str) -> Result<(), DxfError> {
    if !v.is_finite() || v <= 0.0 {
        return Err(DxfError::MutationError(format!(
            "{field} must be finite and > 0, got {v}"
        )));
    }
    Ok(())
}

fn ensure_non_empty(s: &str, field: &str) -> Result<(), DxfError> {
    if s.trim().is_empty() {
        return Err(DxfError::MutationError(format!("{field} cannot be empty")));
    }
    Ok(())
}

fn ensure_handles_non_empty(handles: &[String], field: &str) -> Result<(), DxfError> {
    if handles.is_empty() || handles.iter().any(|h| h.trim().is_empty()) {
        return Err(DxfError::MutationError(format!(
            "{field} must be non-empty and contain valid hex handles"
        )));
    }
    Ok(())
}

fn normalize_handle(h: &str) -> String {
    let trimmed = h
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .to_ascii_uppercase();
    let no_zeros = trimmed.trim_start_matches('0');
    if trimmed.is_empty() {
        String::new()
    } else if no_zeros.is_empty() {
        "0".to_string()
    } else {
        no_zeros.to_string()
    }
}

fn ensure_erase_safe_with_raw_order(
    raw_hatches: &[RawHatchEntity],
    raw_unsupported: &[RawPreservedEntity],
) -> Result<(), DxfError> {
    if raw_hatches.iter().any(|h| h.handle.is_none())
        || raw_unsupported.iter().any(|u| u.handle.is_none())
    {
        return Err(DxfError::MutationError(
            "Cannot safely execute Erase or Mirror(erase_source=true) when handle-less raw-preserved entities exist in ENTITIES because relative entity ordering across deletions cannot be guaranteed."
                .into(),
        ));
    }
    Ok(())
}

/// Request to preview a headless DXF mutation batch and issue an H1 HMAC-SHA256 approval token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DxfBatchPreviewRequest {
    #[serde(default)]
    pub unit_override: Option<DxfDrawingUnits>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_revision: Option<u64>,
    #[serde(default)]
    pub chunk_size: Option<usize>,
    pub operations: Vec<DxfMutationOp>,
}

/// Summary and signed approval token returned by [`preview_dxf_batch`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfBatchPreviewResponse {
    pub source_fingerprint: String,
    pub source_units: DxfDrawingUnits,
    pub plan_sha256: String,
    pub preview_token: String,
    pub total_operations: usize,
    pub chunk_size: usize,
    pub planned_chunk_count: usize,
    pub globally_atomic: bool,
    pub created_operations_estimate: usize,
    pub modified_operations_estimate: usize,
    pub erased_operations_estimate: usize,
    pub preserved_raw_entities_count: usize,
    pub preservation: DxfPreservationSummary,
    pub diff_summary: String,
}

/// Authorized apply request bound to the signed preview token and source DXF fingerprint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DxfBatchApplyRequest {
    #[serde(default)]
    pub unit_override: Option<DxfDrawingUnits>,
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
    #[serde(default)]
    pub output_path: Option<String>,
    /// Optional test/diagnostics injection point causing the specified 0-based chunk to fail
    /// mid-transaction AFTER preceding chunks were committed separately.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fail_on_chunk_index: Option<usize>,
    pub operations: Vec<DxfMutationOp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfChunkExecutionRecord {
    pub chunk_index: usize,
    pub op_start_index: usize,
    pub op_end_index_exclusive: usize,
    pub status: String,
    pub committed_to_disk: bool,
    pub created_handles: Vec<String>,
    pub modified_handles: Vec<String>,
    pub erased_handles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resulting_fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfBatchApplyReport {
    pub target_path: String,
    pub source_fingerprint: String,
    pub final_fingerprint: Option<String>,
    pub source_units: DxfDrawingUnits,
    pub plan_sha256: String,
    pub total_operations: usize,
    pub chunk_count: usize,
    pub globally_atomic: bool,
    /// `"committed"`, `"rolled_back"`, or `"partial_chunk_failure"`
    pub transaction_state: String,
    pub reconciliation_required: bool,
    pub readback_verified: bool,
    pub preserved_raw_entities_count: usize,
    pub preservation: DxfPreservationSummary,
    pub created_handles: Vec<String>,
    pub modified_handles: Vec<String>,
    pub erased_handles: Vec<String>,
    pub chunks: Vec<DxfChunkExecutionRecord>,
}

fn validate_chunk_and_ops(
    operations: &[DxfMutationOp],
    chunk_size: Option<usize>,
) -> Result<usize, DxfError> {
    if operations.is_empty() {
        return Err(DxfError::MutationError(
            "mutation batch must contain at least one operation".into(),
        ));
    }
    if operations.len() > MAX_DXF_BATCH_TOTAL_OPERATIONS {
        return Err(DxfError::MutationError(format!(
            "mutation batch operation count ({}) exceeds limit ({MAX_DXF_BATCH_TOTAL_OPERATIONS})",
            operations.len()
        )));
    }
    let cs = chunk_size.unwrap_or(DEFAULT_DXF_MUTATION_CHUNK_SIZE);
    if cs == 0 || cs > MAX_DXF_MUTATION_CHUNK_SIZE {
        return Err(DxfError::MutationError(format!(
            "chunk_size must be in 1..={MAX_DXF_MUTATION_CHUNK_SIZE}, got {cs}"
        )));
    }
    for op in operations {
        op.validate()?;
    }
    Ok(cs)
}

pub fn compute_dxf_plan_sha256(
    source_fingerprint: &str,
    unit_override: Option<DxfDrawingUnits>,
    chunk_size: usize,
    operations: &[DxfMutationOp],
) -> Result<String, DxfError> {
    let serialized =
        serde_json::to_vec(&(source_fingerprint, unit_override, chunk_size, operations)).map_err(
            |e| DxfError::MutationError(format!("failed to serialize DXF mutation plan: {e}")),
        )?;
    let mut hasher = Sha256::new();
    hasher.update(DXF_BATCH_APPLY_TOKEN_DOMAIN.as_bytes());
    hasher.update(b"|");
    hasher.update(&serialized);
    Ok(hex::encode(hasher.finalize()))
}

fn ensure_ascii_dxf_for_mutation(path: &Path) -> Result<(), DxfError> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| {
        DxfError::MutationError(format!("failed to open '{}': {e}", path.display()))
    })?;
    let mut head = [0u8; 20];
    let n = f.read(&mut head).map_err(|e| {
        DxfError::MutationError(format!("failed to read '{}': {e}", path.display()))
    })?;
    if head[..n].starts_with(b"AutoCAD Binary DXF") {
        return Err(DxfError::MutationError(
            "binary DXF mutation/export is blocked because raw entity preservation is only supported for ASCII DXF"
                .into(),
        ));
    }
    Ok(())
}

/// Validates operations against the live DXF state, computes a canonical diff summary,
/// and issues a signed HMAC-SHA256 preview token bound to the source DXF fingerprint.
pub fn preview_dxf_batch(
    input_path: impl AsRef<Path>,
    request: &DxfBatchPreviewRequest,
) -> Result<DxfBatchPreviewResponse, DxfError> {
    let chunk_size = validate_chunk_and_ops(&request.operations, request.chunk_size)?;
    ensure_ascii_dxf_for_mutation(input_path.as_ref())?;
    let doc = load_dxf_document(input_path)?;
    if !doc.raw_scan.is_ascii || !doc.raw_scan.preservation.mutation_eligible {
        return Err(DxfError::MutationError(
            "binary DXF mutation/export is blocked because raw entity preservation is only supported for ASCII DXF"
                .into(),
        ));
    }
    let (source_units, _scale) = resolve_drawing_units(&doc.drawing, request.unit_override)?;

    let mut known_blocks: BTreeSet<String> = doc.drawing.blocks().map(|b| b.name.clone()).collect();
    let mut known_handles: BTreeSet<String> = doc
        .drawing
        .entities()
        .filter(|e| e.common.handle.0 != 0)
        .map(|e| format!("{:X}", e.common.handle.0))
        .collect();
    for h in &doc.raw_scan.model_hatches {
        if let Some(ref handle) = h.handle {
            known_handles.insert(normalize_handle(handle));
        }
    }
    for u in &doc.raw_scan.model_unsupported {
        if let Some(ref handle) = u.handle {
            known_handles.insert(normalize_handle(handle));
        }
    }

    let mut created_est = 0usize;
    let mut modified_est = 0usize;
    let mut erased_est = 0usize;

    let mut known_linetypes: BTreeSet<String> = doc
        .drawing
        .line_types()
        .map(|lt| lt.name.to_ascii_uppercase())
        .chain(
            ["CONTINUOUS", "BYLAYER", "BYBLOCK"]
                .into_iter()
                .map(str::to_string),
        )
        .collect();
    let mut known_layers: BTreeSet<String> = doc
        .drawing
        .layers()
        .map(|l| l.name.to_ascii_uppercase())
        .collect();

    let mut erased_in_plan: BTreeSet<String> = BTreeSet::new();
    for op in &request.operations {
        match op {
            DxfMutationOp::CreateLayer { name, linetype, .. } => {
                if let Some(ref lt) = linetype {
                    if !known_linetypes.contains(&lt.to_ascii_uppercase()) {
                        return Err(DxfError::MutationError(format!(
                            "CreateLayer references missing linetype '{lt}'"
                        )));
                    }
                }
                known_layers.insert(name.to_ascii_uppercase());
                modified_est += 1;
            }
            DxfMutationOp::SetLayerProperties { name, linetype, .. } => {
                if !known_layers.contains(&name.to_ascii_uppercase()) {
                    return Err(DxfError::MutationError(format!(
                        "SetLayerProperties target layer '{name}' not found"
                    )));
                }
                if let Some(ref lt) = linetype {
                    if !known_linetypes.contains(&lt.to_ascii_uppercase()) {
                        return Err(DxfError::MutationError(format!(
                            "SetLayerProperties references missing linetype '{lt}'"
                        )));
                    }
                }
                modified_est += 1;
            }
            DxfMutationOp::CreateLine { .. }
            | DxfMutationOp::CreateCircle { .. }
            | DxfMutationOp::CreateArc { .. }
            | DxfMutationOp::CreateLwPolyline { .. }
            | DxfMutationOp::CreateText { .. }
            | DxfMutationOp::CreateDimension { .. } => created_est += 1,
            DxfMutationOp::InsertBlock { block_name, .. } => {
                if !known_blocks.contains(block_name) {
                    return Err(DxfError::MutationError(format!(
                        "InsertBlock references undefined block '{block_name}'"
                    )));
                }
                created_est += 1;
            }
            DxfMutationOp::Copy { handles, .. } | DxfMutationOp::Offset { handles, .. } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                created_est += handles.len();
            }
            DxfMutationOp::Move { handles, .. }
            | DxfMutationOp::Rotate { handles, .. }
            | DxfMutationOp::Scale { handles, .. }
            | DxfMutationOp::SetProperties { handles, .. } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                modified_est += handles.len();
            }
            DxfMutationOp::Mirror {
                handles,
                erase_source,
                ..
            } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                created_est += handles.len();
                if *erase_source {
                    ensure_erase_safe_with_raw_order(
                        &doc.raw_scan.model_hatches,
                        &doc.raw_scan.model_unsupported,
                    )?;
                    for h in handles {
                        erased_in_plan.insert(normalize_handle(h));
                    }
                    erased_est += handles.len();
                }
            }
            DxfMutationOp::Erase { handles } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                ensure_erase_safe_with_raw_order(
                    &doc.raw_scan.model_hatches,
                    &doc.raw_scan.model_unsupported,
                )?;
                for h in handles {
                    erased_in_plan.insert(normalize_handle(h));
                }
                erased_est += handles.len();
            }
            DxfMutationOp::CreatePointOrDivide {
                points_m,
                along_curve_handle,
                equal_segments,
                block_name,
                ..
            } => {
                if let Some(ref bn) = block_name {
                    if !known_blocks.contains(bn) {
                        return Err(DxfError::MutationError(format!(
                            "CreatePointOrDivide references undefined block '{bn}'"
                        )));
                    }
                }
                if let Some(pts) = points_m {
                    created_est += pts.len();
                } else if let Some(ref ch) = along_curve_handle {
                    ensure_targets_exist(
                        &known_handles,
                        &erased_in_plan,
                        std::slice::from_ref(ch),
                    )?;
                    created_est += equal_segments.unwrap_or(4);
                }
            }
            DxfMutationOp::CreateEllipse { .. }
            | DxfMutationOp::CreateSpline { .. }
            | DxfMutationOp::CreateRayOrXline { .. }
            | DxfMutationOp::CreateDonutOrSolid2d { .. } => {
                created_est += 1;
            }
            DxfMutationOp::CreateRegion2d { .. } => {
                return Err(DxfError::MutationError(
                    "create_region_2d requires LIVE_AUTOCAD_DOTNET (AutoCAD Region.CreateFromCurves ACIS kernel) and is unsupported in headless DXF".into(),
                ));
            }
            DxfMutationOp::TrimCurves {
                handles,
                cutting_edge_handles,
                ..
            } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                ensure_targets_exist(&known_handles, &erased_in_plan, cutting_edge_handles)?;
                ensure_erase_safe_with_raw_order(
                    &doc.raw_scan.model_hatches,
                    &doc.raw_scan.model_unsupported,
                )?;
                modified_est += handles.len();
            }
            DxfMutationOp::ExtendCurves {
                handles,
                boundary_edge_handles,
                ..
            } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                ensure_targets_exist(&known_handles, &erased_in_plan, boundary_edge_handles)?;
                modified_est += handles.len();
            }
            DxfMutationOp::FilletCurves {
                handles,
                second_handle,
                radius_m,
                trim_inputs,
                ..
            } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                if let Some(ref sh) = second_handle {
                    ensure_targets_exist(
                        &known_handles,
                        &erased_in_plan,
                        std::slice::from_ref(sh),
                    )?;
                }
                if *radius_m > 0.0 && (handles.len() == 2 || second_handle.is_some()) {
                    created_est += 1;
                }
                if trim_inputs.unwrap_or(true) {
                    modified_est += handles.len() + usize::from(second_handle.is_some());
                }
            }
            DxfMutationOp::ChamferCurves {
                handles,
                second_handle,
                trim_inputs,
                ..
            } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                if let Some(ref sh) = second_handle {
                    ensure_targets_exist(
                        &known_handles,
                        &erased_in_plan,
                        std::slice::from_ref(sh),
                    )?;
                }
                created_est += 1;
                if trim_inputs.unwrap_or(true) {
                    modified_est += handles.len() + usize::from(second_handle.is_some());
                }
            }
            DxfMutationOp::JoinCurves { handles, .. } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                ensure_erase_safe_with_raw_order(
                    &doc.raw_scan.model_hatches,
                    &doc.raw_scan.model_unsupported,
                )?;
                for h in handles {
                    erased_in_plan.insert(normalize_handle(h));
                }
                erased_est += handles.len();
                created_est += 1;
            }
            DxfMutationOp::BreakOrSplitCurve { handles, .. } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                ensure_erase_safe_with_raw_order(
                    &doc.raw_scan.model_hatches,
                    &doc.raw_scan.model_unsupported,
                )?;
                for h in handles {
                    erased_in_plan.insert(normalize_handle(h));
                }
                erased_est += handles.len();
                created_est += handles.len() * 2;
            }
            DxfMutationOp::ExplodeEntities {
                handles,
                erase_source,
                ..
            } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                if erase_source.unwrap_or(true) {
                    ensure_erase_safe_with_raw_order(
                        &doc.raw_scan.model_hatches,
                        &doc.raw_scan.model_unsupported,
                    )?;
                    for h in handles {
                        erased_in_plan.insert(normalize_handle(h));
                    }
                    erased_est += handles.len();
                }
                created_est += handles.len() * 2;
            }
            DxfMutationOp::PolylineEditVertices { handles, .. } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                modified_est += handles.len();
            }
            DxfMutationOp::ArrayEntities {
                handles,
                array_kind,
                rows,
                columns,
                item_count,
                ..
            } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                let copies_per = if array_kind == "rectangular" {
                    rows.unwrap_or(1)
                        .saturating_mul(columns.unwrap_or(1))
                        .saturating_sub(1)
                } else {
                    item_count.unwrap_or(2).saturating_sub(1)
                };
                created_est += handles.len() * copies_per;
            }
            DxfMutationOp::OverkillAndSnapEndpoints { handles, .. } => {
                if let Some(hs) = handles {
                    ensure_targets_exist(&known_handles, &erased_in_plan, hs)?;
                }
                ensure_erase_safe_with_raw_order(
                    &doc.raw_scan.model_hatches,
                    &doc.raw_scan.model_unsupported,
                )?;
                modified_est += handles.as_ref().map_or(1, Vec::len);
            }
            DxfMutationOp::UnitsAndLimitsConfigure { .. } | DxfMutationOp::SysvarsSet { .. } => {
                modified_est += 1;
            }
            DxfMutationOp::LinetypeLoadAndList {
                linetypes_to_load, ..
            } => {
                for lt in linetypes_to_load {
                    known_linetypes.insert(lt.trim().to_ascii_uppercase());
                }
                modified_est += 1;
            }
            DxfMutationOp::LayerRename { old_name, new_name } => {
                if !known_layers.contains(&old_name.to_ascii_uppercase()) {
                    return Err(DxfError::MutationError(format!(
                        "LayerRename target layer '{old_name}' not found"
                    )));
                }
                known_layers.remove(&old_name.to_ascii_uppercase());
                known_layers.insert(new_name.to_ascii_uppercase());
                modified_est += 1;
            }
            DxfMutationOp::LayerMerge {
                source_layers,
                target_layer,
                delete_merged_layers,
                ..
            } => {
                for src in source_layers {
                    if !known_layers.contains(&src.to_ascii_uppercase()) {
                        return Err(DxfError::MutationError(format!(
                            "LayerMerge source layer '{src}' not found"
                        )));
                    }
                }
                if !known_layers.contains(&target_layer.to_ascii_uppercase()) {
                    return Err(DxfError::MutationError(format!(
                        "LayerMerge target layer '{target_layer}' not found"
                    )));
                }
                if delete_merged_layers.unwrap_or(true) {
                    for src in source_layers {
                        known_layers.remove(&src.to_ascii_uppercase());
                    }
                }
                modified_est += source_layers.len();
            }
            DxfMutationOp::LayerCloneAndSetCurrent {
                sub_action,
                source_layer,
                target_layer,
                ..
            } => {
                if sub_action == "clone_layer" {
                    let src = source_layer.as_deref().unwrap_or("");
                    if !known_layers.contains(&src.to_ascii_uppercase()) {
                        return Err(DxfError::MutationError(format!(
                            "LayerClone source layer '{src}' not found"
                        )));
                    }
                    known_layers.insert(target_layer.to_ascii_uppercase());
                } else if !known_layers.contains(&target_layer.to_ascii_uppercase()) {
                    return Err(DxfError::MutationError(format!(
                        "Layer '{target_layer}' not found"
                    )));
                } else if sub_action == "delete_empty" {
                    known_layers.remove(&target_layer.to_ascii_uppercase());
                }
                modified_est += 1;
            }
            DxfMutationOp::LayerStateManage { .. }
            | DxfMutationOp::TextstyleManage { .. }
            | DxfMutationOp::DimstyleAndTablestyleManage { .. } => {
                modified_est += 1;
            }
            DxfMutationOp::BlockDefine {
                block_name,
                source_handles,
                source_entity_disposition,
                ..
            } => {
                if let Some(ref hs) = source_handles {
                    ensure_targets_exist(&known_handles, &erased_in_plan, hs)?;
                    if source_entity_disposition.as_deref() == Some("delete") {
                        ensure_erase_safe_with_raw_order(
                            &doc.raw_scan.model_hatches,
                            &doc.raw_scan.model_unsupported,
                        )?;
                        for h in hs {
                            erased_in_plan.insert(normalize_handle(h));
                        }
                        erased_est += hs.len();
                    } else if source_entity_disposition.as_deref() == Some("replace_with_insert") {
                        ensure_erase_safe_with_raw_order(
                            &doc.raw_scan.model_hatches,
                            &doc.raw_scan.model_unsupported,
                        )?;
                        for h in hs {
                            erased_in_plan.insert(normalize_handle(h));
                        }
                        erased_est += hs.len();
                        created_est += 1;
                    }
                }
                known_blocks.insert(block_name.clone());
                modified_est += 1;
            }
            DxfMutationOp::BlockRenameOrReplace {
                sub_action,
                old_block_name,
                new_block_name,
                target_insert_handles,
                ..
            } => {
                let known_blocks_upper: BTreeSet<String> = known_blocks
                    .iter()
                    .map(|b| b.to_ascii_uppercase())
                    .collect();
                if !known_blocks_upper.contains(&old_block_name.to_ascii_uppercase()) {
                    return Err(DxfError::MutationError(format!(
                        "Block '{old_block_name}' not found"
                    )));
                }
                if sub_action == "replace_references"
                    && !known_blocks_upper.contains(&new_block_name.to_ascii_uppercase())
                {
                    return Err(DxfError::MutationError(format!(
                        "Replacement block '{new_block_name}' not found"
                    )));
                }
                if let Some(ref hs) = target_insert_handles {
                    ensure_targets_exist(&known_handles, &erased_in_plan, hs)?;
                }
                if sub_action == "rename_definition" {
                    known_blocks.insert(new_block_name.clone());
                }
                modified_est += 1;
            }
            DxfMutationOp::BlockAttributeEditOrSync {
                updates,
                attsync_block_names,
                ..
            } => {
                if let Some(ref ups) = updates {
                    let hs: Vec<String> = ups.iter().map(|u| u.handle.clone()).collect();
                    ensure_targets_exist(&known_handles, &erased_in_plan, &hs)?;
                    modified_est += ups.len();
                }
                if let Some(ref bs) = attsync_block_names {
                    modified_est += bs.len();
                }
            }
            DxfMutationOp::WblockExport {
                block_name,
                source_handles,
                ..
            } => {
                if let Some(ref bn) = block_name {
                    let known_blocks_upper: BTreeSet<String> = known_blocks
                        .iter()
                        .map(|b| b.to_ascii_uppercase())
                        .collect();
                    if !known_blocks_upper.contains(&bn.to_ascii_uppercase()) {
                        return Err(DxfError::MutationError(format!(
                            "WblockExport block '{bn}' not found"
                        )));
                    }
                }
                if let Some(ref hs) = source_handles {
                    ensure_targets_exist(&known_handles, &erased_in_plan, hs)?;
                }
                created_est += 1;
            }
            DxfMutationOp::XrefAttachOrDetach { .. }
            | DxfMutationOp::XrefReloadUnloadRepath { .. } => {
                return Err(DxfError::MutationError(
                    "external XREF operations require LIVE_AUTOCAD_DOTNET and cannot run in headless DXF".into(),
                ));
            }
            DxfMutationOp::EditMleader { .. } => {
                return Err(DxfError::MutationError(
                    "edit_mleader requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
            DxfMutationOp::EditTableCells { .. } => {
                return Err(DxfError::MutationError(
                    "edit_table_cells requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
            DxfMutationOp::ModifyWhere {
                where_filter,
                expected_match_count,
                expected_resolved_handles_sha256,
                set_action,
            } => {
                let (_, scale) = resolve_drawing_units(&doc.drawing, request.unit_override)?;
                let mode = where_filter
                    .mode
                    .as_deref()
                    .unwrap_or("by_visual_properties");
                let (matched, _, _, _) = evaluate_selection_filter_on_drawing(
                    &doc.drawing,
                    &doc.raw_scan.layer_flags,
                    scale,
                    mode,
                    where_filter,
                )?;
                let hs: Vec<String> = matched.into_iter().map(|(h, _, _, _)| h).collect();
                if let Some(exp_cnt) = expected_match_count {
                    if hs.len() != *exp_cnt {
                        return Err(DxfError::MutationError(format!(
                            "STALE_DRAWING_CONTEXT: ModifyWhere expected_match_count={exp_cnt}, actual={}",
                            hs.len()
                        )));
                    }
                }
                if let Some(ref exp_sha) = expected_resolved_handles_sha256 {
                    let act_sha = selection_handles_sha256(&hs);
                    if !act_sha.eq_ignore_ascii_case(exp_sha) {
                        return Err(DxfError::MutationError(
                            "STALE_DRAWING_CONTEXT: ModifyWhere resolved handles SHA-256 changed before apply".into(),
                        ));
                    }
                }
                if set_action.erase.unwrap_or(false) {
                    ensure_erase_safe_with_raw_order(
                        &doc.raw_scan.model_hatches,
                        &doc.raw_scan.model_unsupported,
                    )?;
                    erased_est += hs.len();
                } else {
                    modified_est += hs.len();
                }
            }
            DxfMutationOp::CreateWipeout { .. } | DxfMutationOp::CreateLeaderOrMleader { .. } => {
                created_est += 1
            }
            DxfMutationOp::CreateRevisionCloud {
                revision_tag_text, ..
            } => {
                created_est += if revision_tag_text
                    .as_ref()
                    .is_some_and(|t| !t.trim().is_empty())
                {
                    3
                } else {
                    1
                };
            }
            DxfMutationOp::TextReplaceAndNormalize {
                handles: Some(handles),
                ..
            }
            | DxfMutationOp::TextEditAndMask { handles, .. } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                modified_est += handles.len();
            }
            DxfMutationOp::TextReplaceAndNormalize { handles: None, .. } => modified_est += 1,
            DxfMutationOp::CreateDimensionExtended {
                dimension_subtype, ..
            } => {
                if dimension_subtype == "arc_length" {
                    return Err(DxfError::MutationError(
                        "CreateDimensionExtended subtype 'arc_length' requires LIVE_AUTOCAD_DOTNET"
                            .into(),
                    ));
                }
                created_est += 1;
            }
            DxfMutationOp::CreateDimensionChainOrBaseline {
                dim_chain_mode,
                points_m,
                target_polyline_handle,
                ..
            } => {
                if let Some(ref ph) = target_polyline_handle {
                    ensure_targets_exist(
                        &known_handles,
                        &erased_in_plan,
                        std::slice::from_ref(ph),
                    )?;
                }
                let n = points_m.as_ref().map_or(4, Vec::len);
                created_est += n.saturating_sub(1)
                    + usize::from(
                        dim_chain_mode == "chain_with_overall"
                            || dim_chain_mode == "polyline_exterior_auto",
                    );
            }
            DxfMutationOp::CreateTable { table_rows, .. } => {
                created_est += table_rows.len() + 4;
            }
            DxfMutationOp::CreateHatch {
                outer_boundary_handles,
                inner_island_handles,
                ..
            } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, outer_boundary_handles)?;
                if let Some(ref ih) = inner_island_handles {
                    ensure_targets_exist(&known_handles, &erased_in_plan, ih)?;
                }
                created_est += 1;
            }
            DxfMutationOp::EditHatch { handles, .. } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, handles)?;
                modified_est += handles.len();
            }
            DxfMutationOp::HatchBoundaryReconstructOrEdit {
                handle,
                sub_action,
                inner_island_handles,
                ..
            } => {
                ensure_targets_exist(
                    &known_handles,
                    &erased_in_plan,
                    std::slice::from_ref(handle),
                )?;
                if let Some(ref ih) = inner_island_handles {
                    ensure_targets_exist(&known_handles, &erased_in_plan, ih)?;
                }
                if sub_action == "reconstruct_boundary_entities" {
                    created_est += 1;
                } else {
                    modified_est += 1;
                }
            }
            DxfMutationOp::BoundaryTrace { seed_points_m, .. } => {
                created_est += seed_points_m.len();
            }
            DxfMutationOp::ManageDrawOrderAndFrames {
                handles,
                reference_handle,
                ..
            } => {
                if let Some(ref hs) = handles {
                    ensure_targets_exist(&known_handles, &erased_in_plan, hs)?;
                    modified_est += hs.len();
                } else {
                    modified_est += 1;
                }
                if let Some(ref rh) = reference_handle {
                    ensure_targets_exist(
                        &known_handles,
                        &erased_in_plan,
                        std::slice::from_ref(rh),
                    )?;
                }
            }
            DxfMutationOp::LayoutLifecycle { .. } => {
                modified_est += 1;
            }
            DxfMutationOp::LayoutReorderAndPageSetup { .. } => {
                return Err(DxfError::MutationError(
                    "layout_reorder_and_page_setup requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
            DxfMutationOp::ViewportCreate { .. } => {
                created_est += 1;
            }
            DxfMutationOp::ViewportInspectScaleLock { .. } => {
                modified_est += 1;
            }
            DxfMutationOp::NamedViewManage { .. } => {
                modified_est += 1;
            }
            DxfMutationOp::ChangeSpace { source_handles, .. } => {
                ensure_targets_exist(&known_handles, &erased_in_plan, source_handles)?;
                modified_est += source_handles.len();
            }
            DxfMutationOp::BatchPlotMultiLayoutPdf { .. } => {
                return Err(DxfError::MutationError(
                    "batch_plot_multi_layout_pdf requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
        }
    }

    let total_operations = request.operations.len();
    let planned_chunk_count = total_operations.div_ceil(chunk_size);
    let globally_atomic = planned_chunk_count == 1;
    let plan_sha256 = compute_dxf_plan_sha256(
        &doc.fingerprint,
        request.unit_override,
        chunk_size,
        &request.operations,
    )?;

    let preview_token = SignedApprovalToken::issue(
        DXF_BATCH_APPLY_TOKEN_DOMAIN,
        &plan_sha256,
        request.project_id.as_deref(),
        request.project_revision,
        DEFAULT_APPROVAL_TTL_SECONDS,
    )
    .map_err(DxfError::MutationError)?;

    let preserved_raw_entities_count = doc.raw_scan.model_hatches.len()
        + doc.raw_scan.model_unsupported.len()
        + doc
            .raw_scan
            .block_hatches
            .values()
            .map(Vec::len)
            .sum::<usize>()
        + doc
            .raw_scan
            .block_unsupported
            .values()
            .map(Vec::len)
            .sum::<usize>();
    let diff_summary = format!(
        "{total_operations} ops in {planned_chunk_count} chunk(s) (chunk_size={chunk_size}, globally_atomic={globally_atomic}): +{created_est} create, ~{modified_est} modify, -{erased_est} erase"
    );

    Ok(DxfBatchPreviewResponse {
        source_fingerprint: doc.fingerprint,
        source_units,
        plan_sha256,
        preview_token,
        total_operations,
        chunk_size,
        planned_chunk_count,
        globally_atomic,
        created_operations_estimate: created_est,
        modified_operations_estimate: modified_est,
        erased_operations_estimate: erased_est,
        preserved_raw_entities_count,
        preservation: doc.raw_scan.preservation,
        diff_summary,
    })
}

fn ensure_targets_exist(
    known_handles: &BTreeSet<String>,
    erased_in_plan: &BTreeSet<String>,
    handles: &[String],
) -> Result<(), DxfError> {
    for raw in handles {
        let h = normalize_handle(raw);
        if erased_in_plan.contains(&h) || !known_handles.contains(&h) {
            return Err(DxfError::MutationError(format!(
                "target handle '{h}' not found or already erased in batch"
            )));
        }
    }
    Ok(())
}

/// Applies an approved headless DXF mutation plan with HMAC-SHA256 + single-use nonce consumption,
/// chunked execution above `chunk_size` (`<= 1,000`), atomic temp/backup write, and readback verification.
pub fn apply_dxf_batch(
    input_path: impl AsRef<Path>,
    workspace: Option<&Path>,
    request: &DxfBatchApplyRequest,
) -> Result<DxfBatchApplyReport, DxfError> {
    if !request.approved {
        return Err(DxfError::MutationError(
            "DXF batch apply requires approved=true".into(),
        ));
    }
    if request.approval_reference.trim().is_empty() {
        return Err(DxfError::MutationError(
            "DXF batch apply requires non-empty approval_reference".into(),
        ));
    }

    let chunk_size = validate_chunk_and_ops(&request.operations, request.chunk_size)?;
    ensure_ascii_dxf_for_mutation(input_path.as_ref())?;
    let doc = load_dxf_document(input_path.as_ref())?;
    if !doc.raw_scan.is_ascii || !doc.raw_scan.preservation.mutation_eligible {
        return Err(DxfError::MutationError(
            "binary DXF mutation/export is blocked because raw entity preservation is only supported for ASCII DXF"
                .into(),
        ));
    }
    if !doc
        .fingerprint
        .eq_ignore_ascii_case(request.expected_source_fingerprint.trim())
    {
        return Err(DxfError::StaleDrawingRevision {
            expected: request.expected_source_fingerprint.clone(),
            actual: doc.fingerprint,
        });
    }

    let (source_units, scale) = resolve_drawing_units(&doc.drawing, request.unit_override)?;
    let plan_sha256 = compute_dxf_plan_sha256(
        &doc.fingerprint,
        request.unit_override,
        chunk_size,
        &request.operations,
    )?;

    SignedApprovalToken::verify_and_consume(
        workspace,
        &request.preview_token,
        DXF_BATCH_APPLY_TOKEN_DOMAIN,
        &plan_sha256,
        request.project_id.as_deref(),
        request.project_revision,
    )
    .map_err(DxfError::MutationError)?;

    let target_path = request
        .output_path
        .as_deref()
        .map(Path::new)
        .unwrap_or_else(|| input_path.as_ref());

    let mut drawing = doc.drawing;
    let mut preserved_hatches = doc.raw_scan.model_hatches.clone();
    let mut preserved_unsupported = doc.raw_scan.model_unsupported.clone();
    let mut block_hatches = doc.raw_scan.block_hatches.clone();
    let mut block_unsupported = doc.raw_scan.block_unsupported.clone();
    let mut model_order = doc.raw_scan.model_entity_order.clone();
    let mut block_order = doc.raw_scan.block_entity_order.clone();
    let mut layer_flags = doc.raw_scan.layer_flags.clone();
    let mut preservation_summary = doc.raw_scan.preservation.clone();
    let block_preserved_count: usize = block_hatches.values().map(Vec::len).sum::<usize>()
        + block_unsupported.values().map(Vec::len).sum::<usize>();

    let inv_scale = 1.0 / scale;
    let chunk_slices: Vec<&[DxfMutationOp]> = request.operations.chunks(chunk_size).collect();
    let chunk_count = chunk_slices.len();
    let globally_atomic = chunk_count == 1;

    let mut chunks = Vec::with_capacity(chunk_count);
    let mut all_created = Vec::new();
    let mut all_modified = Vec::new();
    let mut all_erased = Vec::new();
    let mut last_fingerprint = Some(doc.fingerprint.clone());

    for (chunk_idx, slice) in chunk_slices.iter().enumerate() {
        let op_start = chunk_idx * chunk_size;
        let op_end = op_start + slice.len();

        // Snapshot mutable state before executing this chunk so chunk-level failure rolls back
        // this chunk's in-memory changes cleanly without falsifying previously committed chunks.
        let mut working_hatches = preserved_hatches.clone();
        let mut working_unsupported = preserved_unsupported.clone();
        let mut working_block_hatches = block_hatches.clone();
        let mut working_block_unsupported = block_unsupported.clone();
        let mut working_block_order = block_order.clone();
        let mut working_layer_flags = layer_flags.clone();
        let bytes_before_chunk = serialize_drawing_with_preserved(
            &drawing,
            &PreservedSerializeContext {
                raw_hatches: &working_hatches,
                raw_unsupported: &working_unsupported,
                block_hatches: &working_block_hatches,
                block_unsupported: &working_block_unsupported,
                model_order: &model_order,
                block_order: &working_block_order,
                layer_flags: &working_layer_flags,
            },
        )?;
        let mut working_drawing = Drawing::load(&mut std::io::Cursor::new(&bytes_before_chunk))?;

        let chunk_exec = (|| -> Result<ChunkOpHandles, DxfError> {
            if request.fail_on_chunk_index == Some(chunk_idx) {
                return Err(DxfError::MutationError(format!(
                    "injected chunk failure at chunk_index={chunk_idx}"
                )));
            }
            let mut exec_ctx = ChunkExecContext {
                drawing: &mut working_drawing,
                raw_hatches: &mut working_hatches,
                raw_unsupported: &mut working_unsupported,
                block_hatches: &mut working_block_hatches,
                block_unsupported: &mut working_block_unsupported,
                block_order: &mut working_block_order,
                layer_flags: &mut working_layer_flags,
                workspace,
                scale,
                inv_scale,
            };
            execute_chunk_ops(&mut exec_ctx, slice)
        })();

        match chunk_exec {
            Ok((c_handles, m_handles, e_handles)) => {
                let staged_bytes = serialize_drawing_with_preserved(
                    &working_drawing,
                    &PreservedSerializeContext {
                        raw_hatches: &working_hatches,
                        raw_unsupported: &working_unsupported,
                        block_hatches: &working_block_hatches,
                        block_unsupported: &working_block_unsupported,
                        model_order: &model_order,
                        block_order: &working_block_order,
                        layer_flags: &working_layer_flags,
                    },
                )?;
                let expected_fp = compute_bytes_sha256(&staged_bytes);
                write_file_atomically(target_path, &staged_bytes).map_err(|e| {
                    DxfError::ExportError(format!("atomic DXF chunk {chunk_idx} write failed: {e}"))
                })?;
                let reloaded_scan = verify_dxf_chunk_readback(
                    target_path,
                    &expected_fp,
                    &c_handles,
                    &e_handles,
                    &model_order,
                    &working_block_order,
                )?;

                drawing = working_drawing;
                preserved_hatches = reloaded_scan.model_hatches;
                preserved_unsupported = reloaded_scan.model_unsupported;
                block_hatches = reloaded_scan.block_hatches;
                block_unsupported = reloaded_scan.block_unsupported;
                model_order = reloaded_scan.model_entity_order;
                block_order = reloaded_scan.block_entity_order;
                layer_flags = working_layer_flags;
                preservation_summary.order_preserved = true;
                last_fingerprint = Some(expected_fp.clone());

                all_created.extend(c_handles.iter().cloned());
                all_modified.extend(m_handles.iter().cloned());
                all_erased.extend(e_handles.iter().cloned());

                chunks.push(DxfChunkExecutionRecord {
                    chunk_index: chunk_idx,
                    op_start_index: op_start,
                    op_end_index_exclusive: op_end,
                    status: "committed".to_string(),
                    committed_to_disk: true,
                    created_handles: c_handles,
                    modified_handles: m_handles,
                    erased_handles: e_handles,
                    resulting_fingerprint: Some(expected_fp),
                    error: None,
                });
            }
            Err(err) => {
                chunks.push(DxfChunkExecutionRecord {
                    chunk_index: chunk_idx,
                    op_start_index: op_start,
                    op_end_index_exclusive: op_end,
                    status: "rolled_back".to_string(),
                    committed_to_disk: false,
                    created_handles: Vec::new(),
                    modified_handles: Vec::new(),
                    erased_handles: Vec::new(),
                    resulting_fingerprint: None,
                    error: Some(err.to_string()),
                });

                let any_committed = chunks.iter().any(|c| c.committed_to_disk);
                let transaction_state = if any_committed {
                    "partial_chunk_failure"
                } else {
                    "rolled_back"
                }
                .to_string();

                return Ok(DxfBatchApplyReport {
                    target_path: target_path.display().to_string(),
                    source_fingerprint: doc.fingerprint,
                    final_fingerprint: last_fingerprint,
                    source_units,
                    plan_sha256,
                    total_operations: request.operations.len(),
                    chunk_count,
                    globally_atomic,
                    transaction_state,
                    reconciliation_required: any_committed,
                    readback_verified: false,
                    preserved_raw_entities_count: preserved_hatches.len()
                        + preserved_unsupported.len()
                        + block_preserved_count,
                    preservation: preservation_summary.clone(),
                    created_handles: all_created,
                    modified_handles: all_modified,
                    erased_handles: all_erased,
                    chunks,
                });
            }
        }
    }

    Ok(DxfBatchApplyReport {
        target_path: target_path.display().to_string(),
        source_fingerprint: doc.fingerprint,
        final_fingerprint: last_fingerprint,
        source_units,
        plan_sha256,
        total_operations: request.operations.len(),
        chunk_count,
        globally_atomic,
        transaction_state: "committed".to_string(),
        reconciliation_required: false,
        readback_verified: true,
        preserved_raw_entities_count: preserved_hatches.len()
            + preserved_unsupported.len()
            + block_preserved_count,
        preservation: preservation_summary,
        created_handles: all_created,
        modified_handles: all_modified,
        erased_handles: all_erased,
        chunks,
    })
}

fn verify_dxf_chunk_readback(
    path: &Path,
    expected_fingerprint: &str,
    expected_created: &[String],
    expected_erased: &[String],
    pre_model_order: &[DxfOrderedEntityToken],
    pre_block_order: &BTreeMap<String, Vec<DxfOrderedEntityToken>>,
) -> Result<crate::raw_scan::RawDxfScan, DxfError> {
    let loaded = load_dxf_document(path)?;
    if !loaded
        .fingerprint
        .eq_ignore_ascii_case(expected_fingerprint)
    {
        return Err(DxfError::ExportVerificationFailed(format!(
            "DXF readback fingerprint mismatch: expected {expected_fingerprint}, got {}",
            loaded.fingerprint
        )));
    }
    let mut present: BTreeSet<String> = loaded
        .drawing
        .entities()
        .filter(|e| e.common.handle.0 != 0)
        .map(|e| format!("{:X}", e.common.handle.0))
        .collect();
    for h in &loaded.raw_scan.model_hatches {
        if let Some(ref hh) = h.handle {
            present.insert(normalize_handle(hh));
        }
    }
    for u in &loaded.raw_scan.model_unsupported {
        if let Some(ref hh) = u.handle {
            present.insert(normalize_handle(hh));
        }
    }
    for (_, _, vp) in read_xrecord_json::<DxfViewportRecord>(&loaded.drawing, CEMP_VIEWPORT_PREFIX)
    {
        present.insert(normalize_handle(&vp.handle));
    }
    for c in expected_created {
        if !present.contains(&normalize_handle(c)) {
            return Err(DxfError::ExportVerificationFailed(format!(
                "created handle '{c}' missing after DXF readback"
            )));
        }
    }
    for e in expected_erased {
        if present.contains(&normalize_handle(e)) {
            return Err(DxfError::ExportVerificationFailed(format!(
                "erased handle '{e}' still present after DXF readback"
            )));
        }
    }

    let erased_set: BTreeSet<String> = expected_erased
        .iter()
        .map(|e| normalize_handle(e))
        .collect();
    verify_container_relative_order(
        "ENTITIES",
        pre_model_order,
        &erased_set,
        &loaded.raw_scan.model_entity_order,
        true,
    )?;
    for (bname, pre_tokens) in pre_block_order {
        let actual_tokens = loaded
            .raw_scan
            .block_entity_order
            .get(bname)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        verify_container_relative_order(bname, pre_tokens, &erased_set, actual_tokens, false)?;
    }

    Ok(loaded.raw_scan)
}

fn verify_container_relative_order(
    container_name: &str,
    pre_tokens: &[DxfOrderedEntityToken],
    erased_handles: &BTreeSet<String>,
    actual_tokens: &[DxfOrderedEntityToken],
    require_structured_handles: bool,
) -> Result<(), DxfError> {
    let mut act_cursor = 0usize;
    for tok in pre_tokens {
        if let Some(ref h) = tok.handle {
            if erased_handles.contains(&normalize_handle(h)) {
                continue;
            }
        }
        let check_handle = require_structured_handles
            || tok.support_class == DxfEntitySupportClass::UnsupportedRawPreserved
            || tok.entity_type.eq_ignore_ascii_case("HATCH");
        let found = (act_cursor..actual_tokens.len()).find(|&idx| {
            let act = &actual_tokens[idx];
            if !act.entity_type.eq_ignore_ascii_case(&tok.entity_type) {
                return false;
            }
            if !check_handle {
                return true;
            }
            match (&tok.handle, &act.handle) {
                (Some(eh), Some(ah)) => normalize_handle(eh) == normalize_handle(ah),
                (None, _) => true,
                (Some(_), None) => false,
            }
        });
        match found {
            Some(pos) => act_cursor = pos + 1,
            None => {
                return Err(DxfError::ExportVerificationFailed(format!(
                    "relative DXF entity ordering drifted in '{container_name}' for {} (seq={}, handle={:?})",
                    tok.entity_type, tok.sequence_index, tok.handle
                )));
            }
        }
    }
    Ok(())
}

fn ensure_unique_handles_on_add(drawing: &mut Drawing, mut entity: Entity) -> String {
    let existing: BTreeSet<u64> = drawing.entities().map(|e| e.common.handle.0).collect();
    let max_tries = existing.len().saturating_add(16);
    for _ in 0..max_tries {
        let added = drawing.add_entity(entity.clone());
        let h = added.common.handle.0;
        if h != 0 && !existing.contains(&h) {
            return format!("{:X}", h);
        }
        let idx = drawing.entities().count().saturating_sub(1);
        entity = drawing.remove_entity(idx).unwrap_or(entity);
    }
    let added = drawing.add_entity(entity);
    format!("{:X}", added.common.handle.0)
}

fn make_common(layer: &str, color_index: Option<i16>) -> EntityCommon {
    let mut common = EntityCommon {
        layer: layer.to_string(),
        ..Default::default()
    };
    if let Some(idx) = color_index {
        common.color = Color::from_index(idx.clamp(1, 255) as u8);
    }
    common
}

fn pt_raw(p: &[f64; 3], inv_scale: f64) -> Point {
    Point::new(p[0] * inv_scale, p[1] * inv_scale, p[2] * inv_scale)
}

struct ChunkExecContext<'a> {
    drawing: &'a mut Drawing,
    raw_hatches: &'a mut Vec<RawHatchEntity>,
    raw_unsupported: &'a mut Vec<RawPreservedEntity>,
    block_hatches: &'a mut BTreeMap<String, Vec<RawHatchEntity>>,
    block_unsupported: &'a mut BTreeMap<String, Vec<RawPreservedEntity>>,
    block_order: &'a mut BTreeMap<String, Vec<DxfOrderedEntityToken>>,
    layer_flags: &'a mut BTreeMap<String, crate::raw_scan::RawLayerMeta>,
    workspace: Option<&'a Path>,
    scale: f64,
    inv_scale: f64,
}

fn execute_chunk_ops(
    ctx: &mut ChunkExecContext<'_>,
    ops: &[DxfMutationOp],
) -> Result<ChunkOpHandles, DxfError> {
    let mut created = Vec::new();
    let mut modified = Vec::new();
    let mut erased = Vec::new();

    let drawing = &mut *ctx.drawing;
    let raw_hatches = &mut *ctx.raw_hatches;
    let raw_unsupported = &mut *ctx.raw_unsupported;
    let layer_flags = &mut *ctx.layer_flags;
    let inv_scale = ctx.inv_scale;

    let mut known_linetypes: BTreeSet<String> = drawing
        .line_types()
        .map(|lt| lt.name.to_ascii_uppercase())
        .chain(
            ["CONTINUOUS", "BYLAYER", "BYBLOCK"]
                .into_iter()
                .map(str::to_string),
        )
        .collect();

    for op in ops {
        match op {
            DxfMutationOp::CreateLayer {
                name,
                color_index,
                linetype,
                lineweight,
                is_frozen,
                is_locked,
                is_on,
            } => {
                if let Some(ref lt) = linetype {
                    if !known_linetypes.contains(&lt.to_ascii_uppercase()) {
                        return Err(DxfError::MutationError(format!(
                            "CreateLayer references missing linetype '{lt}'"
                        )));
                    }
                }
                let mut updated = false;
                if let Some(existing) = drawing
                    .layers_mut()
                    .find(|l| l.name.eq_ignore_ascii_case(name))
                {
                    if let Some(c) = color_index {
                        existing.color = Color::from_index((*c).clamp(1, 255) as u8);
                    }
                    existing.is_layer_on = *is_on;
                    if let Some(ref lt) = linetype {
                        existing.line_type_name = lt.clone();
                    }
                    updated = true;
                }
                if !updated {
                    let mut layer = Layer {
                        name: name.clone(),
                        is_layer_on: *is_on,
                        ..Default::default()
                    };
                    if let Some(c) = color_index {
                        layer.color = Color::from_index((*c).clamp(1, 255) as u8);
                    }
                    if let Some(ref lt) = linetype {
                        layer.line_type_name = lt.clone();
                    }
                    drawing.add_layer(layer);
                }
                let meta = layer_flags.entry(name.clone()).or_insert_with(|| {
                    crate::raw_scan::RawLayerMeta {
                        is_on: *is_on,
                        ..Default::default()
                    }
                });
                meta.flags = (meta.flags & !0b0101)
                    | (if *is_frozen { 1 } else { 0 })
                    | (if *is_locked { 4 } else { 0 });
                meta.is_frozen = *is_frozen;
                meta.is_locked = *is_locked;
                meta.is_on = *is_on;
                if let Some(ref lt) = linetype {
                    meta.linetype = Some(lt.clone());
                }
                if let Some(lw) = lineweight {
                    meta.lineweight_raw = Some(*lw);
                }
                modified.push(format!("LAYER:{name}"));
            }
            DxfMutationOp::SetLayerProperties {
                name,
                color_index,
                linetype,
                lineweight,
                is_frozen,
                is_locked,
                is_off,
            } => {
                if let Some(ref lt) = linetype {
                    if !known_linetypes.contains(&lt.to_ascii_uppercase()) {
                        return Err(DxfError::MutationError(format!(
                            "SetLayerProperties references missing linetype '{lt}'"
                        )));
                    }
                }
                let layer_obj = drawing
                    .layers_mut()
                    .find(|l| l.name.eq_ignore_ascii_case(name))
                    .ok_or_else(|| {
                        DxfError::MutationError(format!(
                            "SetLayerProperties target layer '{name}' not found"
                        ))
                    })?;
                if let Some(c) = color_index {
                    layer_obj.color = Color::from_index((*c).clamp(1, 255) as u8);
                }
                if let Some(ref lt) = linetype {
                    layer_obj.line_type_name = lt.clone();
                }
                if let Some(off) = is_off {
                    layer_obj.is_layer_on = !off;
                }
                let actual_name = layer_obj.name.clone();
                let meta = layer_flags.entry(actual_name.clone()).or_insert_with(|| {
                    crate::raw_scan::RawLayerMeta {
                        is_on: true,
                        ..Default::default()
                    }
                });
                if let Some(frozen) = is_frozen {
                    meta.is_frozen = *frozen;
                    meta.flags = (meta.flags & !1) | (if *frozen { 1 } else { 0 });
                }
                if let Some(locked) = is_locked {
                    meta.is_locked = *locked;
                    meta.flags = (meta.flags & !4) | (if *locked { 4 } else { 0 });
                }
                if let Some(off) = is_off {
                    meta.is_on = !off;
                }
                if let Some(ref lt) = linetype {
                    meta.linetype = Some(lt.clone());
                }
                if let Some(lw) = lineweight {
                    meta.lineweight_raw = Some(*lw);
                }
                modified.push(format!("LAYER:{actual_name}"));
            }
            DxfMutationOp::CreateLine {
                start_m,
                end_m,
                layer,
                color_index,
            } => {
                let line = Line::new(pt_raw(start_m, inv_scale), pt_raw(end_m, inv_scale));
                let mut ent = Entity::new(EntityType::Line(line));
                ent.common = make_common(layer, *color_index);
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            DxfMutationOp::CreateCircle {
                center_m,
                radius_m,
                layer,
                color_index,
            } => {
                let c = Circle::new(pt_raw(center_m, inv_scale), *radius_m * inv_scale);
                let mut ent = Entity::new(EntityType::Circle(c));
                ent.common = make_common(layer, *color_index);
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            DxfMutationOp::CreateArc {
                center_m,
                radius_m,
                start_angle_rad,
                end_angle_rad,
                layer,
                color_index,
            } => {
                let a = Arc::new(
                    pt_raw(center_m, inv_scale),
                    *radius_m * inv_scale,
                    start_angle_rad.to_degrees(),
                    end_angle_rad.to_degrees(),
                );
                let mut ent = Entity::new(EntityType::Arc(a));
                ent.common = make_common(layer, *color_index);
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            DxfMutationOp::CreateLwPolyline {
                vertices,
                is_closed,
                layer,
                elevation_m,
                color_index,
            } => {
                let mut poly = LwPolyline::default();
                poly.set_is_closed(*is_closed);
                for v in vertices {
                    poly.vertices.push(LwPolylineVertex {
                        x: v.x_m * inv_scale,
                        y: v.y_m * inv_scale,
                        bulge: v.bulge,
                        ..Default::default()
                    });
                }
                let mut ent = Entity::new(EntityType::LwPolyline(poly));
                ent.common = make_common(layer, *color_index);
                ent.common.elevation = *elevation_m * inv_scale;
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            DxfMutationOp::InsertBlock {
                block_name,
                insertion_point_m,
                scale,
                rotation_deg,
                layer,
                attributes,
            } => {
                if !drawing.blocks().any(|b| b.name == *block_name) {
                    return Err(DxfError::MutationError(format!(
                        "InsertBlock references undefined block '{block_name}'"
                    )));
                }
                let mut ins = Insert {
                    name: block_name.clone(),
                    location: pt_raw(insertion_point_m, inv_scale),
                    x_scale_factor: scale[0],
                    y_scale_factor: scale[1],
                    z_scale_factor: scale[2],
                    rotation: *rotation_deg,
                    extrusion_direction: Vector::z_axis(),
                    ..Default::default()
                };
                for (tag, val) in attributes {
                    let att = Attribute {
                        attribute_tag: tag.clone(),
                        value: val.clone(),
                        location: pt_raw(insertion_point_m, inv_scale),
                        text_height: 2.5,
                        ..Default::default()
                    };
                    ins.add_attribute(drawing, att);
                }
                let mut ent = Entity::new(EntityType::Insert(ins));
                ent.common = make_common(layer, None);
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            DxfMutationOp::CreateText {
                value,
                location_m,
                height_m,
                rotation_deg,
                layer,
                style,
                color_index,
            } => {
                let txt = Text {
                    value: value.clone(),
                    location: pt_raw(location_m, inv_scale),
                    text_height: *height_m * inv_scale,
                    rotation: *rotation_deg,
                    text_style_name: style.clone().unwrap_or_else(|| "STANDARD".to_string()),
                    ..Default::default()
                };
                let mut ent = Entity::new(EntityType::Text(txt));
                ent.common = make_common(layer, *color_index);
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            DxfMutationOp::CreateDimension {
                subtype,
                point1_m,
                point2_m,
                text_mid_point_m,
                layer,
                dim_style,
                override_text,
            } => {
                let p1 = pt_raw(point1_m, inv_scale);
                let p2 = pt_raw(point2_m, inv_scale);
                let mid = pt_raw(text_mid_point_m, inv_scale);
                let actual = ((point2_m[0] - point1_m[0]).powi(2)
                    + (point2_m[1] - point1_m[1]).powi(2)
                    + (point2_m[2] - point1_m[2]).powi(2))
                .sqrt()
                    * inv_scale;
                let dim_type = match subtype {
                    DxfDimensionSubtype::LinearOrAligned => DimensionType::Aligned,
                    DxfDimensionSubtype::Radial => DimensionType::Radius,
                    other => {
                        return Err(DxfError::MutationError(format!(
                            "unsupported CreateDimension subtype {other:?}"
                        )));
                    }
                };
                let mut dim_base = dxf::entities::DimensionBase {
                    definition_point_1: p1.clone(),
                    text_mid_point: mid,
                    dimension_type: dim_type,
                    actual_measurement: actual,
                    text: override_text.clone().unwrap_or_else(|| "<>".to_string()),
                    dimension_style_name: dim_style
                        .clone()
                        .unwrap_or_else(|| "STANDARD".to_string()),
                    ..Default::default()
                };
                dim_base.is_at_user_defined_location = true;

                let specific = match subtype {
                    DxfDimensionSubtype::LinearOrAligned => {
                        EntityType::RotatedDimension(RotatedDimension {
                            dimension_base: dim_base,
                            definition_point_2: p1,
                            definition_point_3: p2,
                            ..Default::default()
                        })
                    }
                    DxfDimensionSubtype::Radial => EntityType::RadialDimension(RadialDimension {
                        dimension_base: dim_base,
                        definition_point_2: p2,
                        ..Default::default()
                    }),
                    _ => unreachable!(),
                };
                let mut ent = Entity::new(specific);
                ent.common = make_common(layer, None);
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            DxfMutationOp::Move { handles, delta_m } => {
                let dx = delta_m[0] * inv_scale;
                let dy = delta_m[1] * inv_scale;
                let dz = delta_m[2] * inv_scale;
                let target_set = normalize_handle_set(handles);
                let mut matched = 0usize;
                for ent in drawing.entities_mut() {
                    let h = format!("{:X}", ent.common.handle.0);
                    if target_set.contains(&h) {
                        transform_entity_translate(ent, dx, dy, dz)?;
                        modified.push(h);
                        matched += 1;
                    }
                }
                if matched != target_set.len() {
                    return Err(DxfError::MutationError(format!(
                        "Move expected {} handle(s), found {matched}",
                        target_set.len()
                    )));
                }
            }
            DxfMutationOp::Copy {
                handles,
                delta_m,
                target_layer,
            } => {
                let dx = delta_m[0] * inv_scale;
                let dy = delta_m[1] * inv_scale;
                let dz = delta_m[2] * inv_scale;
                let target_set = normalize_handle_set(handles);
                let mut clones = Vec::new();
                for ent in drawing.entities() {
                    let h = format!("{:X}", ent.common.handle.0);
                    if target_set.contains(&h) {
                        let mut cloned = ent.clone();
                        transform_entity_translate(&mut cloned, dx, dy, dz)?;
                        if let Some(ref tl) = target_layer {
                            cloned.common.layer = tl.clone();
                        }
                        clones.push(cloned);
                    }
                }
                if clones.len() != target_set.len() {
                    return Err(DxfError::MutationError(format!(
                        "Copy expected {} handle(s), found {}",
                        target_set.len(),
                        clones.len()
                    )));
                }
                for cloned in clones {
                    created.push(ensure_unique_handles_on_add(drawing, cloned));
                }
            }
            DxfMutationOp::Rotate {
                handles,
                base_point_m,
                angle_deg,
            } => {
                let bx = base_point_m[0] * inv_scale;
                let by = base_point_m[1] * inv_scale;
                let angle_rad = angle_deg.to_radians();
                let target_set = normalize_handle_set(handles);
                let mut matched = 0usize;
                for ent in drawing.entities_mut() {
                    let h = format!("{:X}", ent.common.handle.0);
                    if target_set.contains(&h) {
                        transform_entity_rotate(ent, bx, by, angle_rad, *angle_deg)?;
                        modified.push(h);
                        matched += 1;
                    }
                }
                if matched != target_set.len() {
                    return Err(DxfError::MutationError(format!(
                        "Rotate expected {} handle(s), found {matched}",
                        target_set.len()
                    )));
                }
            }
            DxfMutationOp::Scale {
                handles,
                base_point_m,
                factor,
            } => {
                let bx = base_point_m[0] * inv_scale;
                let by = base_point_m[1] * inv_scale;
                let bz = base_point_m[2] * inv_scale;
                let target_set = normalize_handle_set(handles);
                let mut matched = 0usize;
                for ent in drawing.entities_mut() {
                    let h = format!("{:X}", ent.common.handle.0);
                    if target_set.contains(&h) {
                        transform_entity_scale(ent, bx, by, bz, *factor)?;
                        modified.push(h);
                        matched += 1;
                    }
                }
                if matched != target_set.len() {
                    return Err(DxfError::MutationError(format!(
                        "Scale expected {} handle(s), found {matched}",
                        target_set.len()
                    )));
                }
            }
            DxfMutationOp::Mirror {
                handles,
                axis_p1_m,
                axis_p2_m,
                erase_source,
            } => {
                let p1 = [axis_p1_m[0] * inv_scale, axis_p1_m[1] * inv_scale];
                let p2 = [axis_p2_m[0] * inv_scale, axis_p2_m[1] * inv_scale];
                let target_set = normalize_handle_set(handles);
                let mut mirrored = Vec::new();
                for ent in drawing.entities() {
                    let h = format!("{:X}", ent.common.handle.0);
                    if target_set.contains(&h) {
                        let mut cloned = ent.clone();
                        transform_entity_mirror_xy(&mut cloned, p1, p2)?;
                        mirrored.push(cloned);
                    }
                }
                if mirrored.len() != target_set.len() {
                    return Err(DxfError::MutationError(format!(
                        "Mirror expected {} handle(s), found {}",
                        target_set.len(),
                        mirrored.len()
                    )));
                }
                for m_ent in mirrored {
                    created.push(ensure_unique_handles_on_add(drawing, m_ent));
                }
                if *erase_source {
                    ensure_erase_safe_with_raw_order(raw_hatches, raw_unsupported)?;
                    remove_entities_by_handle_set(
                        drawing,
                        raw_hatches,
                        raw_unsupported,
                        &target_set,
                    )?;
                    erased.extend(target_set);
                }
            }
            DxfMutationOp::Offset {
                handles,
                distance_m,
                side_point_m,
            } => {
                let d_raw = *distance_m * inv_scale;
                let side_raw = side_point_m.map(|s| [s[0] * inv_scale, s[1] * inv_scale]);
                let target_set = normalize_handle_set(handles);
                let mut offsets = Vec::new();
                for ent in drawing.entities() {
                    let h = format!("{:X}", ent.common.handle.0);
                    if target_set.contains(&h) {
                        offsets.push(create_offset_entity(ent, d_raw, side_raw)?);
                    }
                }
                if offsets.len() != target_set.len() {
                    return Err(DxfError::MutationError(format!(
                        "Offset expected {} handle(s), found {}",
                        target_set.len(),
                        offsets.len()
                    )));
                }
                for off_ent in offsets {
                    created.push(ensure_unique_handles_on_add(drawing, off_ent));
                }
            }
            DxfMutationOp::Erase { handles } => {
                ensure_erase_safe_with_raw_order(raw_hatches, raw_unsupported)?;
                let target_set = normalize_handle_set(handles);
                let removed = remove_entities_by_handle_set(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    &target_set,
                )?;
                if removed != target_set.len() {
                    return Err(DxfError::MutationError(format!(
                        "Erase expected {} handle(s), removed {removed}",
                        target_set.len()
                    )));
                }
                erased.extend(target_set);
            }
            DxfMutationOp::SetProperties {
                handles,
                target_layer,
                color_index,
            } => {
                let target_set = normalize_handle_set(handles);
                let mut matched = 0usize;
                for ent in drawing.entities_mut() {
                    let h = format!("{:X}", ent.common.handle.0);
                    if target_set.contains(&h) {
                        if let Some(ref l) = target_layer {
                            ent.common.layer = l.clone();
                        }
                        if let Some(c) = color_index {
                            ent.common.color = Color::from_index((*c).clamp(1, 255) as u8);
                        }
                        modified.push(h);
                        matched += 1;
                    }
                }
                if matched != target_set.len() {
                    return Err(DxfError::MutationError(format!(
                        "SetProperties expected {} handle(s), found {matched}",
                        target_set.len()
                    )));
                }
            }
            DxfMutationOp::CreatePointOrDivide {
                points_m,
                along_curve_handle,
                equal_segments,
                spacing_m,
                block_name,
                align_block_to_tangent,
                layer,
                color_index,
            } => {
                let placements: Vec<(Pt2, f64, f64)> = if let Some(pts) = points_m {
                    pts.iter()
                        .map(|p| (Pt2 { x: p[0], y: p[1] }, p[2], 0.0))
                        .collect()
                } else if let Some(ref ch) = along_curve_handle {
                    let scale = 1.0 / inv_scale;
                    let norm_ch = normalize_handle(ch);
                    let ent = drawing
                        .entities()
                        .find(|e| format!("{:X}", e.common.handle.0) == norm_ch)
                        .ok_or_else(|| {
                            DxfError::MutationError(format!(
                                "CreatePointOrDivide target handle '{ch}' not found"
                            ))
                        })?;
                    let (_, curve) = entity_to_curve2d(ent, scale)?;
                    let elev_m = ent.common.elevation * scale;
                    let pts =
                        compute_divide_or_measure_points_2d(&curve, *equal_segments, *spacing_m)
                            .map_err(|e| DxfError::MutationError(e.to_string()))?;
                    pts.into_iter()
                        .map(|(p, tang_deg)| (p, elev_m, tang_deg))
                        .collect()
                } else {
                    return Err(DxfError::MutationError(
                        "CreatePointOrDivide requires points_m or along_curve_handle".into(),
                    ));
                };

                if let Some(ref bn) = block_name {
                    if !drawing.blocks().any(|b| b.name == *bn) {
                        return Err(DxfError::MutationError(format!(
                            "CreatePointOrDivide references undefined block '{bn}'"
                        )));
                    }
                    let align = align_block_to_tangent.unwrap_or(false);
                    for (pt, z_m, tang_deg) in placements {
                        let ins = Insert {
                            name: bn.clone(),
                            location: pt_raw(&[pt.x, pt.y, z_m], inv_scale),
                            x_scale_factor: 1.0,
                            y_scale_factor: 1.0,
                            z_scale_factor: 1.0,
                            rotation: if align { tang_deg } else { 0.0 },
                            extrusion_direction: Vector::z_axis(),
                            ..Default::default()
                        };
                        let mut ent = Entity::new(EntityType::Insert(ins));
                        ent.common = make_common(layer, *color_index);
                        created.push(ensure_unique_handles_on_add(drawing, ent));
                    }
                } else {
                    for (pt, z_m, _) in placements {
                        let mp = ModelPoint {
                            location: pt_raw(&[pt.x, pt.y, z_m], inv_scale),
                            ..Default::default()
                        };
                        let mut ent = Entity::new(EntityType::ModelPoint(mp));
                        ent.common = make_common(layer, *color_index);
                        created.push(ensure_unique_handles_on_add(drawing, ent));
                    }
                }
            }
            DxfMutationOp::CreateEllipse {
                center_m,
                major_axis_m,
                radius_ratio,
                start_angle_rad,
                end_angle_rad,
                layer,
                color_index,
            } => {
                ensure_dxf_min_r14(drawing);
                let el = Ellipse {
                    center: pt_raw(center_m, inv_scale),
                    major_axis: Vector::new(
                        major_axis_m[0] * inv_scale,
                        major_axis_m[1] * inv_scale,
                        major_axis_m[2] * inv_scale,
                    ),
                    normal: Vector::z_axis(),
                    minor_axis_ratio: *radius_ratio,
                    start_parameter: start_angle_rad.unwrap_or(0.0),
                    end_parameter: end_angle_rad.unwrap_or(std::f64::consts::TAU),
                };
                let mut ent = Entity::new(EntityType::Ellipse(el));
                ent.common = make_common(layer, *color_index);
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            DxfMutationOp::CreateSpline {
                fit_points_m,
                control_points_m,
                knots,
                degree,
                is_closed,
                start_tangent,
                end_tangent,
                layer,
                color_index,
            } => {
                ensure_dxf_min_r14(drawing);
                let deg = degree.unwrap_or(3);
                let fit_pts: Vec<Point> = fit_points_m
                    .as_ref()
                    .map(|v| v.iter().map(|p| pt_raw(p, inv_scale)).collect())
                    .unwrap_or_default();
                let ctrl_pts: Vec<Point> = control_points_m
                    .as_ref()
                    .map(|v| v.iter().map(|p| pt_raw(p, inv_scale)).collect())
                    .unwrap_or_default();
                let eff_deg = if !ctrl_pts.is_empty() {
                    deg.min((ctrl_pts.len() as i32) - 1).max(1)
                } else {
                    deg
                };
                let knot_values = if let Some(ks) = knots {
                    ks.clone()
                } else if !ctrl_pts.is_empty() {
                    spline_clamped_knots(ctrl_pts.len(), eff_deg)
                } else {
                    Vec::new()
                };
                let closed_flag = if is_closed.unwrap_or(false) { 1 } else { 0 };
                let sp = Spline {
                    normal: Vector::z_axis(),
                    flags: 8 | closed_flag,
                    degree_of_curve: eff_deg,
                    start_tangent: start_tangent
                        .map(|t| Point::new(t[0], t[1], t[2]))
                        .unwrap_or_else(Point::origin),
                    end_tangent: end_tangent
                        .map(|t| Point::new(t[0], t[1], t[2]))
                        .unwrap_or_else(Point::origin),
                    knot_values,
                    control_points: ctrl_pts,
                    fit_points: fit_pts,
                    ..Default::default()
                };
                let mut ent = Entity::new(EntityType::Spline(sp));
                ent.common = make_common(layer, *color_index);
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            DxfMutationOp::CreateRayOrXline {
                sub_kind,
                base_point_m,
                direction_vector,
                angle_deg,
                layer,
                color_index,
            } => {
                ensure_dxf_min_r14(drawing);
                let (ux, uy, uz) = if let Some(dv) = direction_vector {
                    let len = (dv[0] * dv[0] + dv[1] * dv[1] + dv[2] * dv[2]).sqrt();
                    (dv[0] / len, dv[1] / len, dv[2] / len)
                } else {
                    let a = angle_deg.unwrap_or(0.0).to_radians();
                    (a.cos(), a.sin(), 0.0)
                };
                let dir_vec = Vector::new(ux, uy, uz);
                let specific = if sub_kind == "ray" {
                    EntityType::Ray(Ray {
                        start_point: pt_raw(base_point_m, inv_scale),
                        unit_direction_vector: dir_vec,
                    })
                } else {
                    EntityType::XLine(XLine {
                        first_point: pt_raw(base_point_m, inv_scale),
                        unit_direction_vector: dir_vec,
                    })
                };
                let mut ent = Entity::new(specific);
                ent.common = make_common(layer, *color_index);
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            DxfMutationOp::CreateDonutOrSolid2d {
                sub_kind,
                center_m,
                inner_diameter_m,
                outer_diameter_m,
                corners_m,
                layer,
                color_index,
            } => {
                if sub_kind == "donut" {
                    ensure_dxf_min_r14(drawing);
                    let c = center_m.unwrap_or([0.0, 0.0, 0.0]);
                    let inner = inner_diameter_m.unwrap_or(0.0);
                    let outer = outer_diameter_m.unwrap_or(1.0);
                    let r_mid = 0.25 * (inner + outer) * inv_scale;
                    let width = 0.5 * (outer - inner) * inv_scale;
                    let cx = c[0] * inv_scale;
                    let cy = c[1] * inv_scale;
                    let mut poly = LwPolyline {
                        constant_width: width,
                        vertices: vec![
                            LwPolylineVertex {
                                x: cx - r_mid,
                                y: cy,
                                bulge: 1.0,
                                ..Default::default()
                            },
                            LwPolylineVertex {
                                x: cx + r_mid,
                                y: cy,
                                bulge: 1.0,
                                ..Default::default()
                            },
                        ],
                        ..Default::default()
                    };
                    poly.set_is_closed(true);
                    let mut ent = Entity::new(EntityType::LwPolyline(poly));
                    ent.common = make_common(layer, *color_index);
                    ent.common.elevation = c[2] * inv_scale;
                    created.push(ensure_unique_handles_on_add(drawing, ent));
                } else {
                    let cs = corners_m.as_ref().ok_or_else(|| {
                        DxfError::MutationError("solid2d requires corners_m".into())
                    })?;
                    // AutoCAD DXF SOLID orders edges 0-1-3-2 (bowtie). Store perimeter [0,1,2,3] as (0,1,3,2).
                    let p0 = pt_raw(&cs[0], inv_scale);
                    let p1 = pt_raw(&cs[1], inv_scale);
                    let p2_raw = if cs.len() == 3 {
                        pt_raw(&cs[2], inv_scale)
                    } else {
                        pt_raw(&cs[3], inv_scale)
                    };
                    let p3_raw = pt_raw(&cs[2], inv_scale);
                    let solid = Solid {
                        first_corner: p0,
                        second_corner: p1,
                        third_corner: p2_raw,
                        fourth_corner: p3_raw,
                        thickness: 0.0,
                        extrusion_direction: Vector::z_axis(),
                    };
                    let mut ent = Entity::new(EntityType::Solid(solid));
                    ent.common = make_common(layer, *color_index);
                    created.push(ensure_unique_handles_on_add(drawing, ent));
                }
            }
            DxfMutationOp::CreateRegion2d { .. } => {
                return Err(DxfError::MutationError(
                    "create_region_2d requires LIVE_AUTOCAD_DOTNET (AutoCAD Region.CreateFromCurves ACIS kernel) and is unsupported in headless DXF".into(),
                ));
            }
            DxfMutationOp::TrimCurves {
                handles,
                cutting_edge_handles,
                pick_point_m,
            } => {
                exec_trim_curves(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    inv_scale,
                    handles,
                    cutting_edge_handles,
                    *pick_point_m,
                    &mut created,
                    &mut modified,
                    &mut erased,
                )?;
            }
            DxfMutationOp::ExtendCurves {
                handles,
                boundary_edge_handles,
                end_selector,
                pick_point_m,
            } => {
                exec_extend_curves(
                    drawing,
                    inv_scale,
                    handles,
                    boundary_edge_handles,
                    end_selector.as_deref(),
                    *pick_point_m,
                    &mut modified,
                )?;
            }
            DxfMutationOp::FilletCurves {
                handles,
                second_handle,
                radius_m,
                trim_inputs,
                first_pick_point_m,
                second_pick_point_m,
            } => {
                exec_fillet_curves(
                    drawing,
                    inv_scale,
                    handles,
                    second_handle.as_deref(),
                    *radius_m,
                    trim_inputs.unwrap_or(true),
                    *first_pick_point_m,
                    *second_pick_point_m,
                    &mut created,
                    &mut modified,
                )?;
            }
            DxfMutationOp::ChamferCurves {
                handles,
                second_handle,
                distance_1_m,
                distance_2_m,
                trim_inputs,
                first_pick_point_m,
                second_pick_point_m,
            } => {
                exec_chamfer_curves(
                    drawing,
                    inv_scale,
                    handles,
                    second_handle.as_deref(),
                    *distance_1_m,
                    *distance_2_m,
                    trim_inputs.unwrap_or(true),
                    *first_pick_point_m,
                    *second_pick_point_m,
                    &mut created,
                    &mut modified,
                )?;
            }
            DxfMutationOp::JoinCurves {
                handles,
                fuzz_tolerance_m,
                target_layer,
            } => {
                exec_join_curves(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    inv_scale,
                    handles,
                    fuzz_tolerance_m.unwrap_or(1e-4),
                    target_layer.as_deref(),
                    &mut created,
                    &mut erased,
                )?;
            }
            DxfMutationOp::BreakOrSplitCurve {
                handles,
                point_1_m,
                point_2_m,
            } => {
                exec_break_or_split(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    inv_scale,
                    handles,
                    *point_1_m,
                    *point_2_m,
                    &mut created,
                    &mut erased,
                )?;
            }
            DxfMutationOp::ExplodeEntities {
                handles,
                convert_attributes_to_text,
                erase_source,
            } => {
                exec_explode_entities(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    inv_scale,
                    handles,
                    convert_attributes_to_text.unwrap_or(false),
                    erase_source.unwrap_or(true),
                    &mut created,
                    &mut erased,
                )?;
            }
            DxfMutationOp::PolylineEditVertices {
                handles,
                sub_action,
                vertex_index,
                point_1_m,
                bulge,
                vertices,
                is_closed,
                constant_width_m,
                simplify_tolerance_m,
            } => {
                exec_polyline_edit_vertices(
                    drawing,
                    inv_scale,
                    handles,
                    sub_action,
                    *vertex_index,
                    *point_1_m,
                    *bulge,
                    vertices.as_deref(),
                    *is_closed,
                    *constant_width_m,
                    *simplify_tolerance_m,
                    &mut modified,
                )?;
            }
            DxfMutationOp::ArrayEntities {
                handles,
                array_kind,
                rows,
                columns,
                row_spacing_m,
                column_spacing_m,
                grid_angle_deg,
                center_m,
                item_count,
                fill_angle_deg,
                rotate_items,
            } => {
                exec_array_entities(
                    drawing,
                    inv_scale,
                    handles,
                    array_kind,
                    *rows,
                    *columns,
                    *row_spacing_m,
                    *column_spacing_m,
                    *grid_angle_deg,
                    *center_m,
                    *item_count,
                    *fill_angle_deg,
                    rotate_items.unwrap_or(true),
                    &mut created,
                )?;
            }
            DxfMutationOp::OverkillAndSnapEndpoints {
                handles,
                layer,
                tolerance_m,
                merge_collinear_overlaps,
                snap_micro_gaps,
                max_snap_gap_m,
            } => {
                exec_overkill_and_snap(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    inv_scale,
                    handles.as_deref(),
                    layer.as_deref(),
                    tolerance_m.unwrap_or(1e-4),
                    merge_collinear_overlaps.unwrap_or(true),
                    snap_micro_gaps.unwrap_or(true),
                    max_snap_gap_m.unwrap_or(0.01),
                    &mut created,
                    &mut modified,
                    &mut erased,
                )?;
            }
            DxfMutationOp::UnitsAndLimitsConfigure {
                insunits,
                measurement_system,
                linear_display_format,
                linear_precision,
                angular_display_format,
                angular_precision,
                limits_min_m,
                limits_max_m,
                limcheck,
            } => {
                exec_units_and_limits(
                    drawing,
                    inv_scale,
                    insunits.as_deref(),
                    measurement_system.as_deref(),
                    *linear_display_format,
                    *linear_precision,
                    *angular_display_format,
                    *angular_precision,
                    *limits_min_m,
                    *limits_max_m,
                    *limcheck,
                    &mut modified,
                )?;
            }
            DxfMutationOp::SysvarsSet { updates } => {
                exec_sysvars_set(drawing, updates, &mut modified)?;
            }
            DxfMutationOp::LayerRename { old_name, new_name } => {
                exec_layer_rename(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    ctx.block_hatches,
                    ctx.block_unsupported,
                    layer_flags,
                    old_name,
                    new_name,
                    &mut modified,
                )?;
            }
            DxfMutationOp::LayerMerge {
                source_layers,
                target_layer,
                delete_merged_layers,
                skip_locked_layers,
            } => {
                exec_layer_merge(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    ctx.block_hatches,
                    ctx.block_unsupported,
                    layer_flags,
                    source_layers,
                    target_layer,
                    delete_merged_layers.unwrap_or(true),
                    skip_locked_layers.unwrap_or(false),
                    &mut modified,
                )?;
            }
            DxfMutationOp::LayerCloneAndSetCurrent {
                sub_action,
                target_layer,
                source_layer,
                make_current,
            } => {
                exec_layer_clone_or_set_current(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    layer_flags,
                    sub_action,
                    target_layer,
                    source_layer.as_deref(),
                    make_current.unwrap_or(false),
                    &mut modified,
                )?;
            }
            DxfMutationOp::LayerStateManage {
                state_action,
                state_name,
                mask_flags,
            } => {
                exec_layer_state_manage(
                    drawing,
                    layer_flags,
                    state_action,
                    state_name.as_deref(),
                    mask_flags.as_deref(),
                    &mut modified,
                )?;
            }
            DxfMutationOp::LinetypeLoadAndList {
                linetypes_to_load,
                source_lin_file: _,
                list_only,
            } => {
                exec_linetype_load(
                    drawing,
                    linetypes_to_load,
                    list_only.unwrap_or(false),
                    &mut modified,
                )?;
                if !list_only.unwrap_or(false) {
                    for lt in linetypes_to_load {
                        known_linetypes.insert(lt.trim().to_ascii_uppercase());
                    }
                }
            }
            DxfMutationOp::TextstyleManage {
                style_action,
                style_name,
                font_file_or_family,
                fixed_height_m,
                width_factor,
                oblique_angle_deg,
                set_active,
            } => {
                exec_textstyle_manage(
                    drawing,
                    inv_scale,
                    style_action,
                    style_name.as_deref(),
                    font_file_or_family.as_deref(),
                    *fixed_height_m,
                    *width_factor,
                    *oblique_angle_deg,
                    set_active.unwrap_or(false),
                    &mut modified,
                )?;
            }
            DxfMutationOp::DimstyleAndTablestyleManage {
                style_kind,
                style_action,
                style_name,
                text_style_name,
                overall_scale,
                text_height_m,
                arrow_size_m,
                linear_scale_factor,
                decimal_places,
                set_active,
            } => {
                exec_dimstyle_manage(
                    drawing,
                    inv_scale,
                    style_kind,
                    style_action,
                    style_name.as_deref(),
                    text_style_name.as_deref(),
                    *overall_scale,
                    *text_height_m,
                    *arrow_size_m,
                    *linear_scale_factor,
                    *decimal_places,
                    set_active.unwrap_or(false),
                    &mut modified,
                )?;
            }
            DxfMutationOp::BlockDefine {
                block_name,
                base_point_m,
                source_handles,
                inline_entities,
                attribute_definitions,
                source_entity_disposition,
                overwrite_existing,
            } => {
                exec_block_define(
                    drawing,
                    ctx.block_hatches,
                    ctx.block_unsupported,
                    ctx.block_order,
                    layer_flags,
                    ctx.scale,
                    inv_scale,
                    block_name,
                    *base_point_m,
                    source_handles.as_deref(),
                    inline_entities.as_deref(),
                    attribute_definitions.as_deref(),
                    source_entity_disposition.as_deref().unwrap_or("retain"),
                    overwrite_existing.unwrap_or(false),
                    &mut created,
                    &mut modified,
                    &mut erased,
                )?;
            }
            DxfMutationOp::BlockRenameOrReplace {
                sub_action,
                old_block_name,
                new_block_name,
                target_insert_handles,
                purge_old_block_if_unreferenced,
            } => {
                exec_block_rename_or_replace(
                    drawing,
                    ctx.block_hatches,
                    ctx.block_unsupported,
                    ctx.block_order,
                    sub_action,
                    old_block_name,
                    new_block_name,
                    target_insert_handles.as_deref(),
                    purge_old_block_if_unreferenced.unwrap_or(false),
                    &mut modified,
                )?;
            }
            DxfMutationOp::BlockAttributeEditOrSync {
                updates,
                attsync_block_names,
                fail_on_missing_tag,
            } => {
                exec_block_attribute_edit_or_sync(
                    drawing,
                    inv_scale,
                    updates.as_deref(),
                    attsync_block_names.as_deref(),
                    fail_on_missing_tag.unwrap_or(true),
                    &mut created,
                    &mut modified,
                    &mut erased,
                )?;
            }
            DxfMutationOp::WblockExport {
                block_name,
                source_handles,
                base_point_m,
                target_file_path,
                overwrite,
            } => {
                exec_wblock_export(
                    drawing,
                    ctx.workspace,
                    inv_scale,
                    block_name.as_deref(),
                    source_handles.as_deref(),
                    *base_point_m,
                    target_file_path,
                    overwrite.unwrap_or(false),
                    &mut modified,
                )?;
            }
            DxfMutationOp::XrefAttachOrDetach { .. }
            | DxfMutationOp::XrefReloadUnloadRepath { .. } => {
                return Err(DxfError::MutationError(
                    "external XREF operations require LIVE_AUTOCAD_DOTNET and cannot run in headless DXF".into(),
                ));
            }
            DxfMutationOp::ModifyWhere {
                where_filter,
                expected_match_count,
                expected_resolved_handles_sha256,
                set_action,
            } => {
                exec_modify_where(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    layer_flags,
                    ctx.scale,
                    where_filter,
                    *expected_match_count,
                    expected_resolved_handles_sha256.as_deref(),
                    set_action,
                    &mut modified,
                    &mut erased,
                )?;
            }
            DxfMutationOp::CreateWipeout {
                vertices_m,
                show_frame,
                send_behind_target_handles: _,
                layer,
            } => {
                exec_create_wipeout(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    inv_scale,
                    vertices_m,
                    show_frame.unwrap_or(false),
                    layer,
                    &mut created,
                );
            }
            DxfMutationOp::CreateRevisionCloud {
                boundary_vertices_m,
                arc_chord_length_m,
                revision_tag_text,
                tag_position_m,
                layer,
                color_index,
            } => {
                exec_create_revision_cloud(
                    drawing,
                    inv_scale,
                    boundary_vertices_m,
                    *arc_chord_length_m,
                    revision_tag_text.as_deref(),
                    *tag_position_m,
                    layer,
                    *color_index,
                    &mut created,
                )?;
            }
            DxfMutationOp::TextReplaceAndNormalize {
                find_pattern,
                replace_with,
                is_regex,
                case_sensitive,
                strip_mtext_inline_formatting,
                trim_whitespace,
                allow_dimension_prefix_suffix,
                handles,
                layer_filter,
                scopes,
            } => {
                exec_text_replace_and_normalize(
                    drawing,
                    raw_unsupported,
                    find_pattern.as_deref(),
                    replace_with.as_deref().unwrap_or(""),
                    is_regex.unwrap_or(false),
                    case_sensitive.unwrap_or(false),
                    strip_mtext_inline_formatting.unwrap_or(false),
                    trim_whitespace.unwrap_or(false),
                    allow_dimension_prefix_suffix.unwrap_or(false),
                    handles.as_deref(),
                    layer_filter.as_deref(),
                    scopes.as_deref(),
                    &mut modified,
                )?;
            }
            DxfMutationOp::TextEditAndMask {
                handles,
                text_value,
                text_height_m,
                rotation_deg,
                text_style,
                width_m,
                justification_or_attachment,
                background_mask_enabled,
                background_scale_factor,
                background_aci_color,
            } => {
                exec_text_edit_and_mask(
                    drawing,
                    inv_scale,
                    handles,
                    text_value.as_deref(),
                    *text_height_m,
                    *rotation_deg,
                    text_style.as_deref(),
                    *width_m,
                    justification_or_attachment.as_deref(),
                    *background_mask_enabled,
                    *background_scale_factor,
                    *background_aci_color,
                    &mut modified,
                )?;
            }
            DxfMutationOp::CreateDimensionExtended {
                dimension_subtype,
                vertex_or_origin_m,
                point_1_m,
                point_2_m,
                line_2_start_m,
                line_2_end_m,
                arc_line_point_m,
                dim_style,
                layer,
                color_index,
            } => {
                exec_create_dimension_extended(
                    drawing,
                    inv_scale,
                    dimension_subtype,
                    *vertex_or_origin_m,
                    *point_1_m,
                    *point_2_m,
                    *line_2_start_m,
                    *line_2_end_m,
                    *arc_line_point_m,
                    dim_style.as_deref(),
                    layer,
                    *color_index,
                    &mut created,
                )?;
            }
            DxfMutationOp::CreateDimensionChainOrBaseline {
                dim_chain_mode,
                points_m,
                target_polyline_handle,
                offset_direction_angle_deg,
                first_line_offset_m,
                stack_spacing_m,
                dim_style,
                layer,
                color_index,
            } => {
                exec_create_dimension_chain_or_baseline(
                    drawing,
                    ctx.scale,
                    inv_scale,
                    dim_chain_mode,
                    points_m.as_deref(),
                    target_polyline_handle.as_deref(),
                    *offset_direction_angle_deg,
                    *first_line_offset_m,
                    *stack_spacing_m,
                    dim_style.as_deref(),
                    layer,
                    *color_index,
                    &mut created,
                )?;
            }
            DxfMutationOp::CreateLeaderOrMleader {
                sub_kind,
                arrow_points_m,
                landing_point_m,
                dogleg_length_m,
                text_value,
                text_height_m,
                text_frame_box: _,
                content_block_name: _,
                attributes: _,
                mleader_style: _,
                layer,
                color_index,
            } => {
                exec_create_leader_or_mleader(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    inv_scale,
                    sub_kind,
                    arrow_points_m,
                    *landing_point_m,
                    dogleg_length_m.unwrap_or(0.5),
                    text_value.as_deref(),
                    text_height_m.unwrap_or(0.25),
                    layer,
                    *color_index,
                    &mut created,
                );
            }
            DxfMutationOp::EditMleader { .. } => {
                return Err(DxfError::MutationError(
                    "edit_mleader requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
            DxfMutationOp::CreateTable {
                insertion_point_m,
                title,
                headers,
                table_rows,
                column_widths_m,
                row_height_m,
                text_height_m,
                table_style: _,
                merged_ranges: _,
                layer,
                color_index,
            } => {
                exec_create_table_dxf(
                    drawing,
                    inv_scale,
                    *insertion_point_m,
                    title.as_deref(),
                    headers,
                    table_rows,
                    column_widths_m,
                    *row_height_m,
                    *text_height_m,
                    layer,
                    *color_index,
                    &mut created,
                );
            }
            DxfMutationOp::EditTableCells { .. } => {
                return Err(DxfError::MutationError(
                    "edit_table_cells requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
            DxfMutationOp::CreateHatch {
                outer_boundary_handles,
                inner_island_handles,
                pattern_name,
                pattern_scale,
                pattern_angle_deg,
                associative,
                hatch_style,
                layer,
                color_index,
            } => {
                exec_create_hatch_dxf(
                    drawing,
                    raw_hatches,
                    raw_unsupported,
                    ctx.scale,
                    inv_scale,
                    outer_boundary_handles,
                    inner_island_handles.as_deref().unwrap_or(&[]),
                    pattern_name,
                    pattern_scale.unwrap_or(1.0),
                    pattern_angle_deg.unwrap_or(0.0),
                    associative.unwrap_or(true),
                    hatch_style.as_deref().unwrap_or("Normal"),
                    layer,
                    *color_index,
                    &mut created,
                )?;
            }
            DxfMutationOp::EditHatch {
                handles,
                pattern_name,
                pattern_scale,
                pattern_angle_deg,
                hatch_style,
                origin_pt_m,
                associative,
            } => {
                exec_edit_hatch_dxf(
                    raw_hatches,
                    inv_scale,
                    handles,
                    pattern_name.as_deref(),
                    *pattern_scale,
                    *pattern_angle_deg,
                    hatch_style.as_deref(),
                    *origin_pt_m,
                    *associative,
                    &mut modified,
                )?;
            }
            DxfMutationOp::HatchBoundaryReconstructOrEdit {
                handle,
                sub_action,
                inner_island_handles,
                loop_index,
                reassociate_hatch,
                target_layer,
            } => {
                exec_hatch_boundary_reconstruct_or_edit(
                    drawing,
                    raw_hatches,
                    ctx.scale,
                    inv_scale,
                    handle,
                    sub_action,
                    inner_island_handles.as_deref().unwrap_or(&[]),
                    *loop_index,
                    reassociate_hatch.unwrap_or(false),
                    target_layer.as_deref(),
                    &mut created,
                    &mut modified,
                )?;
            }
            DxfMutationOp::BoundaryTrace {
                seed_points_m,
                layer_filter,
                detect_islands,
                fuzz_tolerance_m,
                target_layer,
                color_index,
            } => {
                exec_boundary_trace_dxf(
                    drawing,
                    ctx.scale,
                    inv_scale,
                    seed_points_m,
                    layer_filter.as_deref(),
                    detect_islands.unwrap_or(true),
                    fuzz_tolerance_m.unwrap_or(1e-4),
                    target_layer,
                    *color_index,
                    &mut created,
                )?;
            }
            DxfMutationOp::ManageDrawOrderAndFrames {
                sub_action,
                handles,
                reference_handle: _,
                wipeout_frame_mode,
            } => {
                if let Some(hs) = handles {
                    for h in hs {
                        modified.push(normalize_handle(h));
                    }
                } else {
                    modified.push(format!("DRAWORDER:{sub_action}"));
                }
                if let Some(m) = wipeout_frame_mode {
                    modified.push(format!("WIPEOUTFRAME:{m}"));
                }
            }
            DxfMutationOp::LayoutLifecycle {
                sub_action,
                layout_name,
                target_layout_name,
                activate_after,
            } => {
                exec_layout_lifecycle_dxf(
                    drawing,
                    sub_action,
                    layout_name,
                    target_layout_name.as_deref(),
                    activate_after.unwrap_or(false),
                    &mut modified,
                )?;
            }
            DxfMutationOp::LayoutReorderAndPageSetup { .. } => {
                return Err(DxfError::MutationError(
                    "layout_reorder_and_page_setup requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
            DxfMutationOp::ViewportCreate {
                layout_name,
                paper_center_mm,
                paper_width_mm,
                paper_height_mm,
                model_view_center_m,
                standard_scale_ratio,
                custom_scale,
                twist_angle_deg,
                locked,
                frozen_layers_in_viewport,
                layer,
            } => {
                exec_viewport_create_dxf(
                    drawing,
                    ctx.scale,
                    layout_name,
                    *paper_center_mm,
                    *paper_width_mm,
                    *paper_height_mm,
                    *model_view_center_m,
                    standard_scale_ratio.as_deref(),
                    *custom_scale,
                    twist_angle_deg.unwrap_or(0.0),
                    locked.unwrap_or(true),
                    frozen_layers_in_viewport.as_deref().unwrap_or(&[]),
                    layer.as_deref().unwrap_or("0"),
                    &mut created,
                )?;
            }
            DxfMutationOp::ViewportInspectScaleLock {
                layout_name,
                viewport_handle,
                inspect_only,
                standard_scale_ratio,
                custom_scale,
                model_view_center_m,
                twist_angle_deg,
                locked,
                freeze_layers,
                thaw_layers,
            } => {
                exec_viewport_inspect_scale_lock_dxf(
                    drawing,
                    ctx.scale,
                    layout_name.as_deref(),
                    viewport_handle.as_deref(),
                    inspect_only.unwrap_or(false),
                    standard_scale_ratio.as_deref(),
                    *custom_scale,
                    *model_view_center_m,
                    *twist_angle_deg,
                    *locked,
                    freeze_layers.as_deref(),
                    thaw_layers.as_deref(),
                    &mut modified,
                )?;
            }
            DxfMutationOp::NamedViewManage {
                view_action,
                view_name,
                view_center_m,
                view_width_m,
                view_height_m,
                associated_layer_state,
            } => {
                exec_named_view_manage_dxf(
                    drawing,
                    inv_scale,
                    view_action,
                    view_name.as_deref(),
                    *view_center_m,
                    *view_width_m,
                    *view_height_m,
                    associated_layer_state.as_deref(),
                    &mut modified,
                )?;
            }
            DxfMutationOp::ChangeSpace {
                source_handles,
                direction,
                layout_name,
                viewport_handle,
            } => {
                exec_change_space_dxf(
                    drawing,
                    inv_scale,
                    source_handles,
                    direction,
                    layout_name,
                    viewport_handle,
                    &mut modified,
                )?;
            }
            DxfMutationOp::BatchPlotMultiLayoutPdf { .. } => {
                return Err(DxfError::MutationError(
                    "batch_plot_multi_layout_pdf requires LIVE_AUTOCAD_DOTNET and is unsupported in headless DXF"
                        .into(),
                ));
            }
        }
    }

    Ok((created, modified, erased))
}

fn ensure_dxf_min_r14(drawing: &mut Drawing) {
    if drawing.header.version < AcadVersion::R14 {
        drawing.header.version = AcadVersion::R2000;
    }
}

fn spline_clamped_knots(control_len: usize, degree: i32) -> Vec<f64> {
    let p = (degree as usize).min(control_len.saturating_sub(1)).max(1);
    let total = control_len + p + 1;
    let interior = total.saturating_sub(2 * (p + 1));
    let mut knots = Vec::with_capacity(total);
    knots.extend(std::iter::repeat_n(0.0, p + 1));
    for i in 1..=interior {
        knots.push((i as f64) / ((interior + 1) as f64));
    }
    knots.extend(std::iter::repeat_n(1.0, p + 1));
    knots
}

fn common_without_handle(template: &EntityCommon) -> EntityCommon {
    EntityCommon {
        layer: template.layer.clone(),
        color: template.color.clone(),
        elevation: template.elevation,
        ..Default::default()
    }
}

fn entity_to_curve2d(ent: &Entity, scale: f64) -> Result<(String, Curve2d), DxfError> {
    let cad = convert_dxf_entity(ent, scale, &GeometricTolerance::default())?;
    let curve = crate::analysis::cad_entity_to_curve2d(&cad).ok_or_else(|| {
        DxfError::MutationError(format!(
            "Entity '{}' ({}) is not a supported 2D curve",
            cad.handle.as_deref().unwrap_or("?"),
            cad.entity_type
        ))
    })?;
    Ok((cad.entity_type, curve))
}

fn collect_curves_by_handles(
    drawing: &Drawing,
    handles: &[String],
    scale: f64,
) -> Result<Vec<(String, EntityCommon, Curve2d)>, DxfError> {
    let mut out = Vec::with_capacity(handles.len());
    for h in handles {
        let norm = normalize_handle(h);
        let ent = drawing
            .entities()
            .find(|e| format!("{:X}", e.common.handle.0) == norm)
            .ok_or_else(|| DxfError::MutationError(format!("Target handle '{h}' not found")))?;
        let (_, curve) = entity_to_curve2d(ent, scale)?;
        out.push((norm, ent.common.clone(), curve));
    }
    Ok(out)
}

fn curve2d_to_entity(
    curve: &Curve2d,
    template: &EntityCommon,
    inv_scale: f64,
) -> Result<Entity, DxfError> {
    let elev_raw = template.elevation;
    let specific = match curve {
        Curve2d::Line { start, end } => EntityType::Line(Line::new(
            Point::new(start.x * inv_scale, start.y * inv_scale, elev_raw),
            Point::new(end.x * inv_scale, end.y * inv_scale, elev_raw),
        )),
        Curve2d::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
        } => EntityType::Arc(Arc::new(
            Point::new(center.x * inv_scale, center.y * inv_scale, elev_raw),
            radius * inv_scale,
            start_angle_rad.to_degrees(),
            end_angle_rad.to_degrees(),
        )),
        Curve2d::LwPolyline { vertices, closed } => {
            let mut poly = LwPolyline::default();
            poly.set_is_closed(*closed);
            for v in vertices {
                poly.vertices.push(LwPolylineVertex {
                    x: v.x * inv_scale,
                    y: v.y * inv_scale,
                    bulge: v.bulge,
                    ..Default::default()
                });
            }
            EntityType::LwPolyline(poly)
        }
        _ => {
            return Err(DxfError::MutationError(
                "Unsupported output Curve2d variant for DXF serialization".into(),
            ));
        }
    };
    let mut ent = Entity::new(specific);
    ent.common = common_without_handle(template);
    Ok(ent)
}

fn apply_curve2d_in_place(
    ent: &mut Entity,
    curve: &Curve2d,
    inv_scale: f64,
) -> Result<bool, DxfError> {
    match (&mut ent.specific, curve) {
        (EntityType::Line(l), Curve2d::Line { start, end }) => {
            l.p1.x = start.x * inv_scale;
            l.p1.y = start.y * inv_scale;
            l.p2.x = end.x * inv_scale;
            l.p2.y = end.y * inv_scale;
            Ok(true)
        }
        (
            EntityType::Arc(a),
            Curve2d::Arc {
                center,
                radius,
                start_angle_rad,
                end_angle_rad,
            },
        ) => {
            a.center.x = center.x * inv_scale;
            a.center.y = center.y * inv_scale;
            a.radius = *radius * inv_scale;
            a.start_angle = start_angle_rad.to_degrees();
            a.end_angle = end_angle_rad.to_degrees();
            Ok(true)
        }
        (EntityType::LwPolyline(poly), Curve2d::LwPolyline { vertices, closed }) => {
            poly.set_is_closed(*closed);
            poly.vertices = vertices
                .iter()
                .map(|v| LwPolylineVertex {
                    x: v.x * inv_scale,
                    y: v.y * inv_scale,
                    bulge: v.bulge,
                    ..Default::default()
                })
                .collect();
            Ok(true)
        }
        _ => Ok(false),
    }
}

#[allow(clippy::too_many_arguments)]
fn exec_trim_curves(
    drawing: &mut Drawing,
    raw_hatches: &mut Vec<RawHatchEntity>,
    raw_unsupported: &mut Vec<RawPreservedEntity>,
    inv_scale: f64,
    handles: &[String],
    cutting_edge_handles: &[String],
    pick_point_m: [f64; 3],
    created: &mut Vec<String>,
    modified: &mut Vec<String>,
    erased: &mut Vec<String>,
) -> Result<(), DxfError> {
    let scale = 1.0 / inv_scale;
    let cutters: Vec<Curve2d> = collect_curves_by_handles(drawing, cutting_edge_handles, scale)?
        .into_iter()
        .map(|(_, _, c)| c)
        .collect();
    let pick = Pt2 {
        x: pick_point_m[0],
        y: pick_point_m[1],
    };
    let targets = collect_curves_by_handles(drawing, handles, scale)?;
    let mut to_erase = BTreeSet::new();
    let mut to_create = Vec::new();
    let mut to_update: Vec<(String, Curve2d)> = Vec::new();

    for (h, common, curve) in targets {
        let res = trim_curve_2d(&curve, &cutters, pick, 1e-6)
            .map_err(|e| DxfError::MutationError(e.to_string()))?;
        match res {
            TrimResult2d::Modified(new_curve) => {
                let same_type = matches!(
                    (&curve, &new_curve),
                    (Curve2d::Line { .. }, Curve2d::Line { .. })
                        | (Curve2d::Arc { .. }, Curve2d::Arc { .. })
                        | (Curve2d::LwPolyline { .. }, Curve2d::LwPolyline { .. })
                );
                if same_type {
                    to_update.push((h, new_curve));
                } else {
                    to_erase.insert(h);
                    to_create.push(curve2d_to_entity(&new_curve, &common, inv_scale)?);
                }
            }
            TrimResult2d::Split(parts) => {
                to_erase.insert(h);
                for part in parts {
                    to_create.push(curve2d_to_entity(&part, &common, inv_scale)?);
                }
            }
            TrimResult2d::Erased => {
                to_erase.insert(h);
            }
        }
    }

    for (h, new_curve) in to_update {
        let ent = drawing
            .entities_mut()
            .find(|e| format!("{:X}", e.common.handle.0) == h)
            .ok_or_else(|| DxfError::MutationError(format!("Target '{h}' disappeared")))?;
        if !apply_curve2d_in_place(ent, &new_curve, inv_scale)? {
            return Err(DxfError::MutationError(format!(
                "Type mismatch updating trimmed entity '{h}'"
            )));
        }
        modified.push(h);
    }
    if !to_erase.is_empty() {
        ensure_erase_safe_with_raw_order(raw_hatches, raw_unsupported)?;
        remove_entities_by_handle_set(drawing, raw_hatches, raw_unsupported, &to_erase)?;
        erased.extend(to_erase);
    }
    for ent in to_create {
        created.push(ensure_unique_handles_on_add(drawing, ent));
    }
    Ok(())
}

fn exec_extend_curves(
    drawing: &mut Drawing,
    inv_scale: f64,
    handles: &[String],
    boundary_edge_handles: &[String],
    end_selector: Option<&str>,
    pick_point_m: Option<[f64; 3]>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let scale = 1.0 / inv_scale;
    let boundaries: Vec<Curve2d> =
        collect_curves_by_handles(drawing, boundary_edge_handles, scale)?
            .into_iter()
            .map(|(_, _, c)| c)
            .collect();
    let sel = match end_selector.unwrap_or("nearest_to_pick") {
        "start" => EndSelector::Start,
        "end" => EndSelector::End,
        "nearest_to_pick" => EndSelector::NearestToPick,
        other => {
            return Err(DxfError::MutationError(format!(
                "unsupported ExtendCurves end_selector '{other}'"
            )));
        }
    };
    let pick = pick_point_m.map(|p| Pt2 { x: p[0], y: p[1] });
    let targets = collect_curves_by_handles(drawing, handles, scale)?;
    for (h, _, curve) in targets {
        let new_curve = extend_curve_2d(&curve, &boundaries, sel, pick, 1e-6)
            .map_err(|e| DxfError::MutationError(e.to_string()))?;
        let ent = drawing
            .entities_mut()
            .find(|e| format!("{:X}", e.common.handle.0) == h)
            .ok_or_else(|| DxfError::MutationError(format!("Target '{h}' not found")))?;
        if !apply_curve2d_in_place(ent, &new_curve, inv_scale)? {
            return Err(DxfError::MutationError(format!(
                "Type mismatch updating extended entity '{h}'"
            )));
        }
        modified.push(h);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_fillet_curves(
    drawing: &mut Drawing,
    inv_scale: f64,
    handles: &[String],
    second_handle: Option<&str>,
    radius_m: f64,
    trim_inputs: bool,
    first_pick_m: Option<[f64; 3]>,
    second_pick_m: Option<[f64; 3]>,
    created: &mut Vec<String>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let scale = 1.0 / inv_scale;
    if handles.len() == 1 && second_handle.is_none() {
        let h = normalize_handle(&handles[0]);
        let items = collect_curves_by_handles(drawing, std::slice::from_ref(&handles[0]), scale)?;
        let (_, _, curve) = &items[0];
        let Curve2d::LwPolyline { vertices, closed } = curve else {
            return Err(DxfError::MutationError(
                "Single-handle FilletCurves requires an LWPOLYLINE".into(),
            ));
        };
        let new_verts = fillet_polyline_2d(vertices, *closed, radius_m, 1e-6)
            .map_err(|e| DxfError::MutationError(e.to_string()))?;
        let ent = drawing
            .entities_mut()
            .find(|e| format!("{:X}", e.common.handle.0) == h)
            .unwrap();
        let _ = apply_curve2d_in_place(
            ent,
            &Curve2d::LwPolyline {
                vertices: new_verts,
                closed: *closed,
            },
            inv_scale,
        )?;
        modified.push(h);
        return Ok(());
    }

    let (h1, h2) = resolve_two_line_handles(handles, second_handle, "FilletCurves")?;
    let pair = collect_curves_by_handles(drawing, &[h1.to_string(), h2.to_string()], scale)?;
    let (norm1, common1, c1) = &pair[0];
    let (norm2, _, c2) = &pair[1];
    let (Curve2d::Line { start: s1, end: e1 }, Curve2d::Line { start: s2, end: e2 }) = (c1, c2)
    else {
        return Err(DxfError::MutationError(
            "Two-handle FilletCurves requires two LINE entities".into(),
        ));
    };
    let p1 = first_pick_m.map(|p| Pt2 { x: p[0], y: p[1] });
    let p2 = second_pick_m.map(|p| Pt2 { x: p[0], y: p[1] });
    let res = fillet_lines_2d(*s1, *e1, *s2, *e2, radius_m, trim_inputs, p1, p2, 1e-6)
        .map_err(|e| DxfError::MutationError(e.to_string()))?;
    if let Some((ns, ne)) = res.first_trimmed {
        let ent1 = drawing
            .entities_mut()
            .find(|e| format!("{:X}", e.common.handle.0) == *norm1)
            .unwrap();
        let _ = apply_curve2d_in_place(ent1, &Curve2d::Line { start: ns, end: ne }, inv_scale)?;
        modified.push(norm1.clone());
    }
    if let Some((ns, ne)) = res.second_trimmed {
        let ent2 = drawing
            .entities_mut()
            .find(|e| format!("{:X}", e.common.handle.0) == *norm2)
            .unwrap();
        let _ = apply_curve2d_in_place(ent2, &Curve2d::Line { start: ns, end: ne }, inv_scale)?;
        modified.push(norm2.clone());
    }
    if let Some(arc_curve) = res.fillet_arc {
        let arc_ent = curve2d_to_entity(&arc_curve, common1, inv_scale)?;
        created.push(ensure_unique_handles_on_add(drawing, arc_ent));
    }
    Ok(())
}

fn resolve_two_line_handles<'a>(
    handles: &'a [String],
    second_handle: Option<&'a str>,
    op_name: &str,
) -> Result<(&'a str, &'a str), DxfError> {
    if handles.len() == 2 {
        Ok((handles[0].as_str(), handles[1].as_str()))
    } else if let (Some(h1), Some(h2)) = (handles.first(), second_handle) {
        Ok((h1.as_str(), h2))
    } else {
        Err(DxfError::MutationError(format!(
            "{op_name} requires two LINE handles"
        )))
    }
}

#[allow(clippy::too_many_arguments)]
fn exec_chamfer_curves(
    drawing: &mut Drawing,
    inv_scale: f64,
    handles: &[String],
    second_handle: Option<&str>,
    distance_1_m: f64,
    distance_2_m: f64,
    trim_inputs: bool,
    first_pick_m: Option<[f64; 3]>,
    second_pick_m: Option<[f64; 3]>,
    created: &mut Vec<String>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let scale = 1.0 / inv_scale;
    let (h1, h2) = resolve_two_line_handles(handles, second_handle, "ChamferCurves")?;
    let pair = collect_curves_by_handles(drawing, &[h1.to_string(), h2.to_string()], scale)?;
    let (norm1, common1, c1) = &pair[0];
    let (norm2, _, c2) = &pair[1];
    let (Curve2d::Line { start: s1, end: e1 }, Curve2d::Line { start: s2, end: e2 }) = (c1, c2)
    else {
        return Err(DxfError::MutationError(
            "ChamferCurves requires two LINE entities".into(),
        ));
    };
    let p1 = first_pick_m.map(|p| Pt2 { x: p[0], y: p[1] });
    let p2 = second_pick_m.map(|p| Pt2 { x: p[0], y: p[1] });
    let res = chamfer_lines_2d(
        *s1,
        *e1,
        *s2,
        *e2,
        distance_1_m,
        distance_2_m,
        trim_inputs,
        p1,
        p2,
    )
    .map_err(|e| DxfError::MutationError(e.to_string()))?;
    if let Some((ns, ne)) = res.first_trimmed {
        let ent1 = drawing
            .entities_mut()
            .find(|e| format!("{:X}", e.common.handle.0) == *norm1)
            .unwrap();
        let _ = apply_curve2d_in_place(ent1, &Curve2d::Line { start: ns, end: ne }, inv_scale)?;
        modified.push(norm1.clone());
    }
    if let Some((ns, ne)) = res.second_trimmed {
        let ent2 = drawing
            .entities_mut()
            .find(|e| format!("{:X}", e.common.handle.0) == *norm2)
            .unwrap();
        let _ = apply_curve2d_in_place(ent2, &Curve2d::Line { start: ns, end: ne }, inv_scale)?;
        modified.push(norm2.clone());
    }
    let ch_line = curve2d_to_entity(
        &Curve2d::Line {
            start: res.chamfer_line.0,
            end: res.chamfer_line.1,
        },
        common1,
        inv_scale,
    )?;
    created.push(ensure_unique_handles_on_add(drawing, ch_line));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_join_curves(
    drawing: &mut Drawing,
    raw_hatches: &mut Vec<RawHatchEntity>,
    raw_unsupported: &mut Vec<RawPreservedEntity>,
    inv_scale: f64,
    handles: &[String],
    fuzz_tolerance_m: f64,
    target_layer: Option<&str>,
    created: &mut Vec<String>,
    erased: &mut Vec<String>,
) -> Result<(), DxfError> {
    let scale = 1.0 / inv_scale;
    ensure_erase_safe_with_raw_order(raw_hatches, raw_unsupported)?;
    ensure_dxf_min_r14(drawing);
    let items = collect_curves_by_handles(drawing, handles, scale)?;
    let mut template = items[0].1.clone();
    if let Some(tl) = target_layer {
        template.layer = tl.to_string();
    }
    let curves: Vec<Curve2d> = items.iter().map(|(_, _, c)| c.clone()).collect();
    let (vertices, closed) = join_curves_to_polyline_2d(&curves, fuzz_tolerance_m)
        .map_err(|e| DxfError::MutationError(e.to_string()))?;
    let target_set = normalize_handle_set(handles);
    remove_entities_by_handle_set(drawing, raw_hatches, raw_unsupported, &target_set)?;
    erased.extend(target_set);
    let poly_ent = curve2d_to_entity(
        &Curve2d::LwPolyline { vertices, closed },
        &template,
        inv_scale,
    )?;
    created.push(ensure_unique_handles_on_add(drawing, poly_ent));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_break_or_split(
    drawing: &mut Drawing,
    raw_hatches: &mut Vec<RawHatchEntity>,
    raw_unsupported: &mut Vec<RawPreservedEntity>,
    inv_scale: f64,
    handles: &[String],
    point_1_m: [f64; 3],
    point_2_m: Option<[f64; 3]>,
    created: &mut Vec<String>,
    erased: &mut Vec<String>,
) -> Result<(), DxfError> {
    let scale = 1.0 / inv_scale;
    ensure_erase_safe_with_raw_order(raw_hatches, raw_unsupported)?;
    let items = collect_curves_by_handles(drawing, handles, scale)?;
    let p1 = Pt2 {
        x: point_1_m[0],
        y: point_1_m[1],
    };
    let p2 = point_2_m.map(|p| Pt2 { x: p[0], y: p[1] });
    let mut to_erase = BTreeSet::new();
    let mut to_create = Vec::new();
    for (h, common, curve) in items {
        let pieces = break_curve_2d(&curve, p1, p2, 1e-6)
            .map_err(|e| DxfError::MutationError(e.to_string()))?;
        to_erase.insert(h);
        for piece in pieces {
            to_create.push(curve2d_to_entity(&piece, &common, inv_scale)?);
        }
    }
    remove_entities_by_handle_set(drawing, raw_hatches, raw_unsupported, &to_erase)?;
    erased.extend(to_erase);
    for ent in to_create {
        created.push(ensure_unique_handles_on_add(drawing, ent));
    }
    Ok(())
}

fn transform_block_child(
    child: &Entity,
    base_point: &Point,
    ins: &Insert,
    parent_common: &EntityCommon,
) -> Result<Option<Entity>, DxfError> {
    let mut cloned = child.clone();
    transform_entity_translate(&mut cloned, -base_point.x, -base_point.y, -base_point.z)?;
    let sx = ins.x_scale_factor;
    let sy = ins.y_scale_factor;
    let sz = ins.z_scale_factor;
    if (sx - sy).abs() > 1e-6 || (sx - sz).abs() > 1e-6 || sx <= 0.0 {
        // Handle axis-aligned scaling on common 2D child entities cleanly.
        match &mut cloned.specific {
            EntityType::Line(l) => {
                l.p1.x *= sx;
                l.p1.y *= sy;
                l.p2.x *= sx;
                l.p2.y *= sy;
            }
            EntityType::LwPolyline(p) => {
                for v in &mut p.vertices {
                    v.x *= sx;
                    v.y *= sy;
                }
            }
            EntityType::ModelPoint(pt) => {
                pt.location.x *= sx;
                pt.location.y *= sy;
            }
            _ => {
                return Err(DxfError::MutationError(
                    "Exploding non-uniform/negative scaled block with curved primitives is unsupported in headless DXF".into(),
                ));
            }
        }
    } else if (sx - 1.0).abs() > 1e-9 {
        transform_entity_scale(&mut cloned, 0.0, 0.0, 0.0, sx)?;
    }
    if ins.rotation.abs() > 1e-9 {
        transform_entity_rotate(
            &mut cloned,
            0.0,
            0.0,
            ins.rotation.to_radians(),
            ins.rotation,
        )?;
    }
    transform_entity_translate(&mut cloned, ins.location.x, ins.location.y, ins.location.z)?;
    if cloned.common.layer == "0" {
        cloned.common.layer = parent_common.layer.clone();
    }
    cloned.common = common_without_handle(&cloned.common);
    Ok(Some(cloned))
}

#[allow(clippy::too_many_arguments)]
fn exec_explode_entities(
    drawing: &mut Drawing,
    raw_hatches: &mut Vec<RawHatchEntity>,
    raw_unsupported: &mut Vec<RawPreservedEntity>,
    inv_scale: f64,
    handles: &[String],
    convert_attributes_to_text: bool,
    erase_source: bool,
    created: &mut Vec<String>,
    erased: &mut Vec<String>,
) -> Result<(), DxfError> {
    if erase_source {
        ensure_erase_safe_with_raw_order(raw_hatches, raw_unsupported)?;
    }
    let target_set = normalize_handle_set(handles);
    let mut matched = 0usize;
    let mut spawned = Vec::new();
    let scale = 1.0 / inv_scale;

    for ent in drawing.entities() {
        let h = format!("{:X}", ent.common.handle.0);
        if !target_set.contains(&h) {
            continue;
        }
        matched += 1;
        match &ent.specific {
            EntityType::LwPolyline(poly) => {
                let verts: Vec<Vertex2d> = poly
                    .vertices
                    .iter()
                    .map(|v| Vertex2d {
                        x: v.x * scale,
                        y: v.y * scale,
                        bulge: v.bulge,
                    })
                    .collect();
                let atomics = polyline_to_atomic_curves(&verts, poly.is_closed());
                if atomics.is_empty() {
                    return Err(DxfError::MutationError(format!(
                        "Explode on polyline '{h}' yielded zero segments"
                    )));
                }
                for seg in atomics {
                    spawned.push(curve2d_to_entity(&seg, &ent.common, inv_scale)?);
                }
            }
            EntityType::Solid(solid) => {
                let c0 = &solid.first_corner;
                let c1 = &solid.second_corner;
                let c2_raw = &solid.third_corner;
                let c3_raw = &solid.fourth_corner;
                let same_last = ((c2_raw.x - c3_raw.x).powi(2)
                    + (c2_raw.y - c3_raw.y).powi(2)
                    + (c2_raw.z - c3_raw.z).powi(2))
                .sqrt()
                    <= 1e-9;
                let corners: Vec<&Point> = if same_last {
                    vec![c0, c1, c2_raw]
                } else {
                    vec![c0, c1, c3_raw, c2_raw]
                };
                for i in 0..corners.len() {
                    let a = corners[i];
                    let b = corners[(i + 1) % corners.len()];
                    let mut seg = Entity::new(EntityType::Line(Line::new(a.clone(), b.clone())));
                    seg.common = common_without_handle(&ent.common);
                    spawned.push(seg);
                }
            }
            EntityType::Insert(ins) => {
                let block = drawing
                    .blocks()
                    .find(|b| b.name == ins.name)
                    .ok_or_else(|| {
                        DxfError::MutationError(format!(
                            "Explode target INSERT '{h}' references missing block '{}'",
                            ins.name
                        ))
                    })?;
                let has_attribs = ins.attributes().next().is_some();
                for child in &block.entities {
                    if let EntityType::AttributeDefinition(attdef) = &child.specific {
                        if convert_attributes_to_text && !has_attribs {
                            let txt = Text {
                                value: attdef.value.clone(),
                                location: attdef.location.clone(),
                                text_height: attdef.text_height,
                                rotation: attdef.rotation,
                                ..Default::default()
                            };
                            let mut txt_ent = Entity::new(EntityType::Text(txt));
                            txt_ent.common = common_without_handle(&child.common);
                            if let Some(placed) = transform_block_child(
                                &txt_ent,
                                &block.base_point,
                                ins,
                                &ent.common,
                            )? {
                                spawned.push(placed);
                            }
                        }
                        continue;
                    }
                    if let Some(placed) =
                        transform_block_child(child, &block.base_point, ins, &ent.common)?
                    {
                        spawned.push(placed);
                    }
                }
                if convert_attributes_to_text {
                    for att in ins.attributes() {
                        let txt = Text {
                            value: att.value.clone(),
                            location: att.location.clone(),
                            text_height: att.text_height,
                            rotation: att.rotation,
                            text_style_name: att.text_style_name.clone(),
                            ..Default::default()
                        };
                        let mut txt_ent = Entity::new(EntityType::Text(txt));
                        txt_ent.common = common_without_handle(&ent.common);
                        spawned.push(txt_ent);
                    }
                }
            }
            other => {
                return Err(DxfError::MutationError(format!(
                    "Explode is unsupported on entity '{h}' ({})",
                    dxf_specific_type_name(other)
                )));
            }
        }
    }
    if matched != target_set.len() {
        return Err(DxfError::MutationError(format!(
            "ExplodeEntities expected {} handle(s), found {matched}",
            target_set.len()
        )));
    }
    if erase_source {
        remove_entities_by_handle_set(drawing, raw_hatches, raw_unsupported, &target_set)?;
        erased.extend(target_set);
    }
    for ent in spawned {
        created.push(ensure_unique_handles_on_add(drawing, ent));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_polyline_edit_vertices(
    drawing: &mut Drawing,
    inv_scale: f64,
    handles: &[String],
    sub_action: &str,
    vertex_index: Option<usize>,
    point_1_m: Option<[f64; 3]>,
    bulge: Option<f64>,
    vertices: Option<&[DxfVertex2D]>,
    is_closed: Option<bool>,
    constant_width_m: Option<f64>,
    simplify_tolerance_m: Option<f64>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let target_set = normalize_handle_set(handles);
    let scale = 1.0 / inv_scale;
    let mut matched = 0usize;
    for ent in drawing.entities_mut() {
        let h = format!("{:X}", ent.common.handle.0);
        if !target_set.contains(&h) {
            continue;
        }
        matched += 1;
        let EntityType::LwPolyline(poly) = &mut ent.specific else {
            return Err(DxfError::MutationError(format!(
                "PolylineEditVertices requires LWPOLYLINE, got '{}' ({})",
                h,
                dxf_specific_type_name(&ent.specific)
            )));
        };
        match sub_action {
            "replace_vertices" => {
                let vs = vertices.ok_or_else(|| {
                    DxfError::MutationError("replace_vertices requires vertices".into())
                })?;
                if vs.len() < 2 {
                    return Err(DxfError::MutationError(
                        "replace_vertices requires at least 2 vertices".into(),
                    ));
                }
                poly.vertices = vs
                    .iter()
                    .map(|v| LwPolylineVertex {
                        x: v.x_m * inv_scale,
                        y: v.y_m * inv_scale,
                        bulge: v.bulge,
                        ..Default::default()
                    })
                    .collect();
            }
            "insert_vertex" => {
                let pt = point_1_m.ok_or_else(|| {
                    DxfError::MutationError("insert_vertex requires point_1_m".into())
                })?;
                let idx = vertex_index
                    .unwrap_or(poly.vertices.len())
                    .min(poly.vertices.len());
                poly.vertices.insert(
                    idx,
                    LwPolylineVertex {
                        x: pt[0] * inv_scale,
                        y: pt[1] * inv_scale,
                        bulge: bulge.unwrap_or(0.0),
                        ..Default::default()
                    },
                );
            }
            "remove_vertex" => {
                let idx = vertex_index.ok_or_else(|| {
                    DxfError::MutationError("remove_vertex requires vertex_index".into())
                })?;
                if idx >= poly.vertices.len() || poly.vertices.len() <= 2 {
                    return Err(DxfError::MutationError(
                        "remove_vertex index out of range or polyline would have < 2 vertices"
                            .into(),
                    ));
                }
                poly.vertices.remove(idx);
            }
            "move_vertex" => {
                let idx = vertex_index.ok_or_else(|| {
                    DxfError::MutationError("move_vertex requires vertex_index".into())
                })?;
                let pt = point_1_m.ok_or_else(|| {
                    DxfError::MutationError("move_vertex requires point_1_m".into())
                })?;
                let v = poly.vertices.get_mut(idx).ok_or_else(|| {
                    DxfError::MutationError("move_vertex vertex_index out of range".into())
                })?;
                v.x = pt[0] * inv_scale;
                v.y = pt[1] * inv_scale;
                if let Some(b) = bulge {
                    v.bulge = b;
                }
            }
            "set_closed" => {
                let cl = is_closed.ok_or_else(|| {
                    DxfError::MutationError("set_closed requires is_closed".into())
                })?;
                poly.set_is_closed(cl);
            }
            "reverse" => {
                let cur: Vec<Vertex2d> = poly
                    .vertices
                    .iter()
                    .map(|v| Vertex2d {
                        x: v.x * scale,
                        y: v.y * scale,
                        bulge: v.bulge,
                    })
                    .collect();
                let rev = reverse_polyline_vertices(&cur);
                poly.vertices = rev
                    .into_iter()
                    .map(|v| LwPolylineVertex {
                        x: v.x * inv_scale,
                        y: v.y * inv_scale,
                        bulge: v.bulge,
                        ..Default::default()
                    })
                    .collect();
            }
            "simplify" => {
                let st = simplify_tolerance_m.unwrap_or(0.001);
                let cur: Vec<Vertex2d> = poly
                    .vertices
                    .iter()
                    .map(|v| Vertex2d {
                        x: v.x * scale,
                        y: v.y * scale,
                        bulge: v.bulge,
                    })
                    .collect();
                let simp = simplify_polyline_rdp(&cur, poly.is_closed(), st)
                    .map_err(|e| DxfError::MutationError(e.to_string()))?;
                poly.vertices = simp
                    .into_iter()
                    .map(|v| LwPolylineVertex {
                        x: v.x * inv_scale,
                        y: v.y * inv_scale,
                        bulge: v.bulge,
                        ..Default::default()
                    })
                    .collect();
            }
            "set_constant_width" => {
                let cw = constant_width_m.ok_or_else(|| {
                    DxfError::MutationError("set_constant_width requires constant_width_m".into())
                })?;
                poly.constant_width = cw * inv_scale;
            }
            _ => unreachable!(),
        }
        modified.push(h);
    }
    if matched != target_set.len() {
        return Err(DxfError::MutationError(format!(
            "PolylineEditVertices expected {} handle(s), found {matched}",
            target_set.len()
        )));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_array_entities(
    drawing: &mut Drawing,
    inv_scale: f64,
    handles: &[String],
    array_kind: &str,
    rows: Option<usize>,
    columns: Option<usize>,
    row_spacing_m: Option<f64>,
    column_spacing_m: Option<f64>,
    grid_angle_deg: Option<f64>,
    center_m: Option<[f64; 3]>,
    item_count: Option<usize>,
    fill_angle_deg: Option<f64>,
    rotate_items: bool,
    created: &mut Vec<String>,
) -> Result<(), DxfError> {
    let target_set = normalize_handle_set(handles);
    let mut sources = Vec::new();
    for ent in drawing.entities() {
        let h = format!("{:X}", ent.common.handle.0);
        if target_set.contains(&h) {
            sources.push(ent.clone());
        }
    }
    if sources.len() != target_set.len() {
        return Err(DxfError::MutationError(format!(
            "ArrayEntities expected {} handle(s), found {}",
            target_set.len(),
            sources.len()
        )));
    }
    let mut clones = Vec::new();
    if array_kind == "rectangular" {
        let deltas = compute_rectangular_array_transforms(
            rows.unwrap_or(1),
            columns.unwrap_or(1),
            row_spacing_m.unwrap_or(0.0),
            column_spacing_m.unwrap_or(0.0),
            grid_angle_deg.unwrap_or(0.0),
        )
        .map_err(|e| DxfError::MutationError(e.to_string()))?;
        for (dx_m, dy_m) in deltas {
            for src in &sources {
                let mut cloned = src.clone();
                transform_entity_translate(&mut cloned, dx_m * inv_scale, dy_m * inv_scale, 0.0)?;
                clones.push(cloned);
            }
        }
    } else {
        let c = center_m.ok_or_else(|| {
            DxfError::MutationError("polar ArrayEntities requires center_m".into())
        })?;
        let transforms = compute_polar_array_transforms(
            Pt2 { x: c[0], y: c[1] },
            item_count.unwrap_or(2),
            fill_angle_deg.unwrap_or(360.0),
            rotate_items,
        )
        .map_err(|e| DxfError::MutationError(e.to_string()))?;
        let cx_raw = c[0] * inv_scale;
        let cy_raw = c[1] * inv_scale;
        let step_count = transforms.len() + 1;
        let fill = fill_angle_deg.unwrap_or(360.0);
        let full = (fill.abs() - 360.0).abs() <= 1e-6;
        let step_deg = if full {
            fill / (step_count as f64)
        } else {
            fill / ((step_count - 1) as f64)
        };
        for (idx, tr) in transforms.into_iter().enumerate() {
            let orbit_rad = ((idx + 1) as f64 * step_deg).to_radians();
            for src in &sources {
                let mut cloned = src.clone();
                if rotate_items {
                    transform_entity_rotate(
                        &mut cloned,
                        cx_raw,
                        cy_raw,
                        tr.rotation_deg.to_radians(),
                        tr.rotation_deg,
                    )?;
                } else {
                    let (cur_x, cur_y) = entity_anchor_xy(&cloned)?;
                    let rx = cur_x - cx_raw;
                    let ry = cur_y - cy_raw;
                    let (s, cs) = orbit_rad.sin_cos();
                    let new_x = cx_raw + rx * cs - ry * s;
                    let new_y = cy_raw + rx * s + ry * cs;
                    transform_entity_translate(&mut cloned, new_x - cur_x, new_y - cur_y, 0.0)?;
                }
                clones.push(cloned);
            }
        }
    }
    for c in clones {
        created.push(ensure_unique_handles_on_add(drawing, c));
    }
    Ok(())
}

fn entity_anchor_xy(ent: &Entity) -> Result<(f64, f64), DxfError> {
    match &ent.specific {
        EntityType::Line(l) => Ok((0.5 * (l.p1.x + l.p2.x), 0.5 * (l.p1.y + l.p2.y))),
        EntityType::Circle(c) => Ok((c.center.x, c.center.y)),
        EntityType::Arc(a) => Ok((a.center.x, a.center.y)),
        EntityType::ModelPoint(p) => Ok((p.location.x, p.location.y)),
        EntityType::Insert(ins) => Ok((ins.location.x, ins.location.y)),
        EntityType::Ellipse(el) => Ok((el.center.x, el.center.y)),
        EntityType::Text(t) => Ok((t.location.x, t.location.y)),
        EntityType::LwPolyline(poly) if !poly.vertices.is_empty() => {
            let n = poly.vertices.len() as f64;
            let sx: f64 = poly.vertices.iter().map(|v| v.x).sum();
            let sy: f64 = poly.vertices.iter().map(|v| v.y).sum();
            Ok((sx / n, sy / n))
        }
        other => Err(DxfError::MutationError(format!(
            "Polar non-rotated array anchor unsupported for {}",
            dxf_specific_type_name(other)
        ))),
    }
}

#[allow(clippy::too_many_arguments)]
fn exec_overkill_and_snap(
    drawing: &mut Drawing,
    raw_hatches: &mut Vec<RawHatchEntity>,
    raw_unsupported: &mut Vec<RawPreservedEntity>,
    inv_scale: f64,
    handles: Option<&[String]>,
    layer: Option<&str>,
    tolerance_m: f64,
    merge_collinear_overlaps: bool,
    snap_micro_gaps: bool,
    max_snap_gap_m: f64,
    created: &mut Vec<String>,
    modified: &mut Vec<String>,
    erased: &mut Vec<String>,
) -> Result<(), DxfError> {
    let scale = 1.0 / inv_scale;
    let tol = GeometricTolerance::default();
    let target_set = handles.map(normalize_handle_set);
    if let Some(ref ts) = target_set {
        let present: BTreeSet<String> = drawing
            .entities()
            .filter(|e| e.common.handle.0 != 0)
            .map(|e| format!("{:X}", e.common.handle.0))
            .collect();
        for h in ts {
            if !present.contains(h) {
                return Err(DxfError::MutationError(format!(
                    "OverkillAndSnapEndpoints target handle '{h}' not found"
                )));
            }
        }
    }

    let audit_entities =
        collect_overkill_audit_entities(drawing, scale, &tol, target_set.as_ref(), layer, created)?;
    let rep = audit_topology_2d(
        &audit_entities,
        tolerance_m,
        0.0,
        max_snap_gap_m,
        0.0,
        false,
        usize::MAX,
    );
    let mut erased_here = BTreeSet::new();

    if !rep.duplicate_erase_handles.is_empty() {
        ensure_erase_safe_with_raw_order(raw_hatches, raw_unsupported)?;
        let dup_set = normalize_handle_set(&rep.duplicate_erase_handles);
        remove_entities_by_handle_set(drawing, raw_hatches, raw_unsupported, &dup_set)?;
        erased.extend(dup_set.iter().cloned());
        erased_here.extend(dup_set);
    }

    if merge_collinear_overlaps && !rep.collinear_merge_plans.is_empty() {
        for plan in &rep.collinear_merge_plans {
            if plan
                .erase_handles
                .iter()
                .any(|h| erased_here.contains(&normalize_handle(h)))
            {
                continue;
            }
            ensure_erase_safe_with_raw_order(raw_hatches, raw_unsupported)?;
            let template_common = drawing
                .entities()
                .find(|e| {
                    format!("{:X}", e.common.handle.0) == normalize_handle(&plan.erase_handles[0])
                })
                .map(|e| e.common.clone())
                .unwrap_or_else(|| make_common(&plan.replacement_layer, None));
            let merge_set = normalize_handle_set(&plan.erase_handles);
            remove_entities_by_handle_set(drawing, raw_hatches, raw_unsupported, &merge_set)?;
            erased.extend(merge_set.iter().cloned());
            erased_here.extend(merge_set);
            let merged_ent = curve2d_to_entity(
                &Curve2d::Line {
                    start: plan.replacement_start,
                    end: plan.replacement_end,
                },
                &template_common,
                inv_scale,
            )?;
            created.push(ensure_unique_handles_on_add(drawing, merged_ent));
        }
    }

    if snap_micro_gaps {
        let mut endpoints: Vec<(String, u8, Pt2)> = Vec::new();
        for ae in collect_overkill_audit_entities(
            drawing,
            scale,
            &tol,
            target_set.as_ref(),
            layer,
            created,
        )? {
            match ae.curve {
                Some(Curve2d::Line { start, end }) => {
                    endpoints.push((ae.handle.clone(), 0, start));
                    endpoints.push((ae.handle, 1, end));
                }
                Some(Curve2d::LwPolyline { vertices, closed })
                    if !closed && vertices.len() >= 2 =>
                {
                    endpoints.push((
                        ae.handle.clone(),
                        2,
                        Pt2 {
                            x: vertices[0].x,
                            y: vertices[0].y,
                        },
                    ));
                    let last = vertices.last().unwrap();
                    endpoints.push((
                        ae.handle,
                        3,
                        Pt2 {
                            x: last.x,
                            y: last.y,
                        },
                    ));
                }
                _ => {}
            }
        }
        let n = endpoints.len();
        let mut visited = vec![false; n];
        let mut snapped_handles = BTreeSet::new();
        for i in 0..n {
            if visited[i] {
                continue;
            }
            visited[i] = true;
            let mut stack = vec![i];
            let mut cluster = vec![i];
            while let Some(u) = stack.pop() {
                for v in 0..n {
                    if !visited[v] && endpoints[u].2.dist(endpoints[v].2) <= max_snap_gap_m {
                        visited[v] = true;
                        stack.push(v);
                        cluster.push(v);
                    }
                }
            }
            if cluster.len() < 2 {
                continue;
            }
            let mut max_d = 0.0f64;
            for &a in &cluster {
                for &b in &cluster {
                    max_d = max_d.max(endpoints[a].2.dist(endpoints[b].2));
                }
            }
            if max_d <= 1e-9 {
                continue;
            }
            let count = cluster.len() as f64;
            let cx = cluster.iter().map(|&idx| endpoints[idx].2.x).sum::<f64>() / count;
            let cy = cluster.iter().map(|&idx| endpoints[idx].2.y).sum::<f64>() / count;
            for idx in cluster {
                let (ref h, slot, _) = endpoints[idx];
                if let Some(ent) = drawing
                    .entities_mut()
                    .find(|e| format!("{:X}", e.common.handle.0) == *h)
                {
                    match (&mut ent.specific, slot) {
                        (EntityType::Line(l), 0) => {
                            l.p1.x = cx * inv_scale;
                            l.p1.y = cy * inv_scale;
                        }
                        (EntityType::Line(l), 1) => {
                            l.p2.x = cx * inv_scale;
                            l.p2.y = cy * inv_scale;
                        }
                        (EntityType::LwPolyline(p), 2) if !p.vertices.is_empty() => {
                            p.vertices[0].x = cx * inv_scale;
                            p.vertices[0].y = cy * inv_scale;
                        }
                        (EntityType::LwPolyline(p), 3) if !p.vertices.is_empty() => {
                            let last = p.vertices.last_mut().unwrap();
                            last.x = cx * inv_scale;
                            last.y = cy * inv_scale;
                        }
                        _ => {}
                    }
                    snapped_handles.insert(h.clone());
                }
            }
        }
        modified.extend(snapped_handles);
    }

    Ok(())
}

fn collect_overkill_audit_entities(
    drawing: &Drawing,
    scale: f64,
    tol: &GeometricTolerance,
    target_set: Option<&BTreeSet<String>>,
    layer: Option<&str>,
    extra_handles: &[String],
) -> Result<Vec<TopologyAuditEntity>, DxfError> {
    let extra_set: BTreeSet<String> = extra_handles.iter().map(|h| normalize_handle(h)).collect();
    let mut out = Vec::new();
    for e in drawing.entities() {
        let h = format!("{:X}", e.common.handle.0);
        if h == "0" {
            continue;
        }
        if let Some(ts) = target_set {
            if !ts.contains(&h) && !extra_set.contains(&h) {
                continue;
            }
        }
        if target_set.is_none() && layer.is_some_and(|l| !e.common.layer.eq_ignore_ascii_case(l)) {
            continue;
        }
        let cad = convert_dxf_entity(e, scale, tol)?;
        let curve = crate::analysis::cad_entity_to_curve2d(&cad);
        out.push(TopologyAuditEntity {
            handle: h,
            layer: cad.layer,
            entity_type: cad.entity_type,
            curve,
            bbox: None,
        });
    }
    Ok(out)
}

fn normalize_handle_set(handles: &[String]) -> BTreeSet<String> {
    handles.iter().map(|h| normalize_handle(h)).collect()
}

fn remove_entities_by_handle_set(
    drawing: &mut Drawing,
    raw_hatches: &mut Vec<RawHatchEntity>,
    raw_unsupported: &mut Vec<RawPreservedEntity>,
    target_set: &BTreeSet<String>,
) -> Result<usize, DxfError> {
    let mut remove_indices = Vec::new();
    let mut removed_handles: BTreeSet<String> = BTreeSet::new();
    for (idx, ent) in drawing.entities().enumerate() {
        let h = format!("{:X}", ent.common.handle.0);
        if target_set.contains(&h) {
            remove_indices.push((idx, h));
        }
    }
    for (idx, h) in remove_indices.into_iter().rev() {
        if drawing.remove_entity(idx).is_some() {
            removed_handles.insert(h);
        }
    }
    raw_hatches.retain(|h| {
        if let Some(ref hh) = h.handle {
            let norm = normalize_handle(hh);
            if target_set.contains(&norm) {
                removed_handles.insert(norm);
                return false;
            }
        }
        true
    });

    raw_unsupported.retain(|u| {
        if let Some(ref hh) = u.handle {
            let norm = normalize_handle(hh);
            if target_set.contains(&norm) {
                removed_handles.insert(norm);
                return false;
            }
        }
        true
    });
    Ok(removed_handles.len())
}

fn translate_point(p: &mut Point, dx: f64, dy: f64, dz: f64) {
    p.x += dx;
    p.y += dy;
    p.z += dz;
}

fn transform_entity_translate(ent: &mut Entity, dx: f64, dy: f64, dz: f64) -> Result<(), DxfError> {
    match &mut ent.specific {
        EntityType::Line(l) => {
            translate_point(&mut l.p1, dx, dy, dz);
            translate_point(&mut l.p2, dx, dy, dz);
        }
        EntityType::Circle(c) => translate_point(&mut c.center, dx, dy, dz),
        EntityType::Arc(a) => translate_point(&mut a.center, dx, dy, dz),
        EntityType::LwPolyline(p) => {
            for v in &mut p.vertices {
                v.x += dx;
                v.y += dy;
            }
            ent.common.elevation += dz;
        }
        EntityType::Polyline(p) => {
            for v in p.vertices_mut() {
                translate_point(&mut v.location, dx, dy, dz);
            }
        }
        EntityType::Text(t) => {
            translate_point(&mut t.location, dx, dy, dz);
            translate_point(&mut t.second_alignment_point, dx, dy, dz);
        }
        EntityType::MText(m) => translate_point(&mut m.insertion_point, dx, dy, dz),
        EntityType::Insert(ins) => {
            translate_point(&mut ins.location, dx, dy, dz);
            for a in ins.attributes_mut() {
                translate_point(&mut a.location, dx, dy, dz);
            }
        }
        EntityType::Ellipse(el) => translate_point(&mut el.center, dx, dy, dz),
        EntityType::Spline(sp) => {
            for pt in &mut sp.control_points {
                translate_point(pt, dx, dy, dz);
            }
            for pt in &mut sp.fit_points {
                translate_point(pt, dx, dy, dz);
            }
        }
        EntityType::Ray(r) => translate_point(&mut r.start_point, dx, dy, dz),
        EntityType::XLine(x) => translate_point(&mut x.first_point, dx, dy, dz),
        EntityType::Solid(s) => {
            translate_point(&mut s.first_corner, dx, dy, dz);
            translate_point(&mut s.second_corner, dx, dy, dz);
            translate_point(&mut s.third_corner, dx, dy, dz);
            translate_point(&mut s.fourth_corner, dx, dy, dz);
        }
        EntityType::Face3D(f) => {
            translate_point(&mut f.first_corner, dx, dy, dz);
            translate_point(&mut f.second_corner, dx, dy, dz);
            translate_point(&mut f.third_corner, dx, dy, dz);
            translate_point(&mut f.fourth_corner, dx, dy, dz);
        }
        EntityType::ModelPoint(pt) => translate_point(&mut pt.location, dx, dy, dz),
        other => {
            return Err(DxfError::MutationError(format!(
                "Translate is unsupported for DXF entity {:?}",
                other
            )));
        }
    }
    Ok(())
}

fn rotate_pt_xy(p: &mut Point, bx: f64, by: f64, angle_rad: f64) {
    let (s, c) = angle_rad.sin_cos();
    let dx = p.x - bx;
    let dy = p.y - by;
    p.x = bx + dx * c - dy * s;
    p.y = by + dx * s + dy * c;
}

fn transform_entity_rotate(
    ent: &mut Entity,
    bx: f64,
    by: f64,
    angle_rad: f64,
    angle_deg: f64,
) -> Result<(), DxfError> {
    match &mut ent.specific {
        EntityType::Line(l) => {
            rotate_pt_xy(&mut l.p1, bx, by, angle_rad);
            rotate_pt_xy(&mut l.p2, bx, by, angle_rad);
        }
        EntityType::Circle(c) => rotate_pt_xy(&mut c.center, bx, by, angle_rad),
        EntityType::Arc(a) => {
            rotate_pt_xy(&mut a.center, bx, by, angle_rad);
            a.start_angle += angle_deg;
            a.end_angle += angle_deg;
        }
        EntityType::LwPolyline(p) => {
            for v in &mut p.vertices {
                let (s, c) = angle_rad.sin_cos();
                let dx = v.x - bx;
                let dy = v.y - by;
                v.x = bx + dx * c - dy * s;
                v.y = by + dx * s + dy * c;
            }
        }
        EntityType::Polyline(p) => {
            for v in p.vertices_mut() {
                rotate_pt_xy(&mut v.location, bx, by, angle_rad);
            }
        }
        EntityType::Text(t) => {
            rotate_pt_xy(&mut t.location, bx, by, angle_rad);
            t.rotation += angle_deg;
        }
        EntityType::Insert(ins) => {
            rotate_pt_xy(&mut ins.location, bx, by, angle_rad);
            ins.rotation += angle_deg;
        }
        EntityType::ModelPoint(pt) => rotate_pt_xy(&mut pt.location, bx, by, angle_rad),
        EntityType::Ellipse(el) => {
            rotate_pt_xy(&mut el.center, bx, by, angle_rad);
            let mut maj = Point::new(el.major_axis.x, el.major_axis.y, el.major_axis.z);
            rotate_pt_xy(&mut maj, 0.0, 0.0, angle_rad);
            el.major_axis = Vector::new(maj.x, maj.y, maj.z);
        }
        EntityType::Spline(sp) => {
            for pt in &mut sp.control_points {
                rotate_pt_xy(pt, bx, by, angle_rad);
            }
            for pt in &mut sp.fit_points {
                rotate_pt_xy(pt, bx, by, angle_rad);
            }
        }
        EntityType::Ray(r) => {
            rotate_pt_xy(&mut r.start_point, bx, by, angle_rad);
            let mut dv = Point::new(
                r.unit_direction_vector.x,
                r.unit_direction_vector.y,
                r.unit_direction_vector.z,
            );
            rotate_pt_xy(&mut dv, 0.0, 0.0, angle_rad);
            r.unit_direction_vector = Vector::new(dv.x, dv.y, dv.z);
        }
        EntityType::XLine(x) => {
            rotate_pt_xy(&mut x.first_point, bx, by, angle_rad);
            let mut dv = Point::new(
                x.unit_direction_vector.x,
                x.unit_direction_vector.y,
                x.unit_direction_vector.z,
            );
            rotate_pt_xy(&mut dv, 0.0, 0.0, angle_rad);
            x.unit_direction_vector = Vector::new(dv.x, dv.y, dv.z);
        }
        EntityType::Solid(s) => {
            rotate_pt_xy(&mut s.first_corner, bx, by, angle_rad);
            rotate_pt_xy(&mut s.second_corner, bx, by, angle_rad);
            rotate_pt_xy(&mut s.third_corner, bx, by, angle_rad);
            rotate_pt_xy(&mut s.fourth_corner, bx, by, angle_rad);
        }
        EntityType::Face3D(f) => {
            rotate_pt_xy(&mut f.first_corner, bx, by, angle_rad);
            rotate_pt_xy(&mut f.second_corner, bx, by, angle_rad);
            rotate_pt_xy(&mut f.third_corner, bx, by, angle_rad);
            rotate_pt_xy(&mut f.fourth_corner, bx, by, angle_rad);
        }
        other => {
            return Err(DxfError::MutationError(format!(
                "Rotate is unsupported for DXF entity {:?}",
                other
            )));
        }
    }
    Ok(())
}

fn scale_pt(p: &mut Point, bx: f64, by: f64, bz: f64, f: f64) {
    p.x = bx + (p.x - bx) * f;
    p.y = by + (p.y - by) * f;
    p.z = bz + (p.z - bz) * f;
}

fn transform_entity_scale(
    ent: &mut Entity,
    bx: f64,
    by: f64,
    bz: f64,
    f: f64,
) -> Result<(), DxfError> {
    match &mut ent.specific {
        EntityType::Line(l) => {
            scale_pt(&mut l.p1, bx, by, bz, f);
            scale_pt(&mut l.p2, bx, by, bz, f);
        }
        EntityType::Circle(c) => {
            scale_pt(&mut c.center, bx, by, bz, f);
            c.radius *= f;
        }
        EntityType::Arc(a) => {
            scale_pt(&mut a.center, bx, by, bz, f);
            a.radius *= f;
        }
        EntityType::LwPolyline(p) => {
            for v in &mut p.vertices {
                v.x = bx + (v.x - bx) * f;
                v.y = by + (v.y - by) * f;
            }
            p.constant_width *= f;
        }
        EntityType::Polyline(p) => {
            for v in p.vertices_mut() {
                scale_pt(&mut v.location, bx, by, bz, f);
            }
        }
        EntityType::Text(t) => {
            scale_pt(&mut t.location, bx, by, bz, f);
            t.text_height *= f;
        }
        EntityType::Insert(ins) => {
            scale_pt(&mut ins.location, bx, by, bz, f);
            ins.x_scale_factor *= f;
            ins.y_scale_factor *= f;
            ins.z_scale_factor *= f;
        }
        EntityType::ModelPoint(pt) => scale_pt(&mut pt.location, bx, by, bz, f),
        EntityType::Ellipse(el) => {
            scale_pt(&mut el.center, bx, by, bz, f);
            el.major_axis = Vector::new(
                el.major_axis.x * f,
                el.major_axis.y * f,
                el.major_axis.z * f,
            );
        }
        EntityType::Spline(sp) => {
            for pt in &mut sp.control_points {
                scale_pt(pt, bx, by, bz, f);
            }
            for pt in &mut sp.fit_points {
                scale_pt(pt, bx, by, bz, f);
            }
        }
        EntityType::Ray(r) => scale_pt(&mut r.start_point, bx, by, bz, f),
        EntityType::XLine(x) => scale_pt(&mut x.first_point, bx, by, bz, f),
        EntityType::Solid(s) => {
            scale_pt(&mut s.first_corner, bx, by, bz, f);
            scale_pt(&mut s.second_corner, bx, by, bz, f);
            scale_pt(&mut s.third_corner, bx, by, bz, f);
            scale_pt(&mut s.fourth_corner, bx, by, bz, f);
        }
        other => {
            return Err(DxfError::MutationError(format!(
                "Scale is unsupported for DXF entity {:?}",
                other
            )));
        }
    }
    Ok(())
}

fn mirror_xy(x: f64, y: f64, p1: [f64; 2], p2: [f64; 2]) -> (f64, f64) {
    let dx = p2[0] - p1[0];
    let dy = p2[1] - p1[1];
    let len_sq = dx * dx + dy * dy;
    let ux = dx / len_sq.sqrt();
    let uy = dy / len_sq.sqrt();
    let vx = x - p1[0];
    let vy = y - p1[1];
    let proj = vx * ux + vy * uy;
    let mx = p1[0] + 2.0 * proj * ux - vx;
    let my = p1[1] + 2.0 * proj * uy - vy;
    (mx, my)
}

fn transform_entity_mirror_xy(
    ent: &mut Entity,
    p1: [f64; 2],
    p2: [f64; 2],
) -> Result<(), DxfError> {
    match &mut ent.specific {
        EntityType::Line(l) => {
            let (x1, y1) = mirror_xy(l.p1.x, l.p1.y, p1, p2);
            let (x2, y2) = mirror_xy(l.p2.x, l.p2.y, p1, p2);
            l.p1.x = x1;
            l.p1.y = y1;
            l.p2.x = x2;
            l.p2.y = y2;
        }
        EntityType::Circle(c) => {
            let (x, y) = mirror_xy(c.center.x, c.center.y, p1, p2);
            c.center.x = x;
            c.center.y = y;
        }
        EntityType::Arc(a) => {
            let sr = a.start_angle.to_radians();
            let er = a.end_angle.to_radians();
            let ps = (a.center.x + sr.cos(), a.center.y + sr.sin());
            let pe = (a.center.x + er.cos(), a.center.y + er.sin());
            let (cx, cy) = mirror_xy(a.center.x, a.center.y, p1, p2);
            let (msx, msy) = mirror_xy(ps.0, ps.1, p1, p2);
            let (mex, mey) = mirror_xy(pe.0, pe.1, p1, p2);
            a.center.x = cx;
            a.center.y = cy;
            a.start_angle = (mey - cy).atan2(mex - cx).to_degrees();
            a.end_angle = (msy - cy).atan2(msx - cx).to_degrees();
        }
        EntityType::LwPolyline(poly) => {
            for v in &mut poly.vertices {
                let (x, y) = mirror_xy(v.x, v.y, p1, p2);
                v.x = x;
                v.y = y;
                v.bulge = -v.bulge;
            }
        }
        EntityType::ModelPoint(pt) => {
            let (x, y) = mirror_xy(pt.location.x, pt.location.y, p1, p2);
            pt.location.x = x;
            pt.location.y = y;
        }
        EntityType::Ellipse(el) => {
            let tip_x = el.center.x + el.major_axis.x;
            let tip_y = el.center.y + el.major_axis.y;
            let (cx, cy) = mirror_xy(el.center.x, el.center.y, p1, p2);
            let (tx, ty) = mirror_xy(tip_x, tip_y, p1, p2);
            el.center.x = cx;
            el.center.y = cy;
            el.major_axis = Vector::new(tx - cx, ty - cy, el.major_axis.z);
        }
        EntityType::Spline(sp) => {
            for pt in &mut sp.control_points {
                let (x, y) = mirror_xy(pt.x, pt.y, p1, p2);
                pt.x = x;
                pt.y = y;
            }
            for pt in &mut sp.fit_points {
                let (x, y) = mirror_xy(pt.x, pt.y, p1, p2);
                pt.x = x;
                pt.y = y;
            }
        }
        EntityType::Ray(r) => {
            let tip_x = r.start_point.x + r.unit_direction_vector.x;
            let tip_y = r.start_point.y + r.unit_direction_vector.y;
            let (bx, by) = mirror_xy(r.start_point.x, r.start_point.y, p1, p2);
            let (tx, ty) = mirror_xy(tip_x, tip_y, p1, p2);
            r.start_point.x = bx;
            r.start_point.y = by;
            r.unit_direction_vector = Vector::new(tx - bx, ty - by, r.unit_direction_vector.z);
        }
        EntityType::XLine(xl) => {
            let tip_x = xl.first_point.x + xl.unit_direction_vector.x;
            let tip_y = xl.first_point.y + xl.unit_direction_vector.y;
            let (bx, by) = mirror_xy(xl.first_point.x, xl.first_point.y, p1, p2);
            let (tx, ty) = mirror_xy(tip_x, tip_y, p1, p2);
            xl.first_point.x = bx;
            xl.first_point.y = by;
            xl.unit_direction_vector = Vector::new(tx - bx, ty - by, xl.unit_direction_vector.z);
        }
        EntityType::Solid(s) => {
            for c in [
                &mut s.first_corner,
                &mut s.second_corner,
                &mut s.third_corner,
                &mut s.fourth_corner,
            ] {
                let (x, y) = mirror_xy(c.x, c.y, p1, p2);
                c.x = x;
                c.y = y;
            }
        }
        other => {
            return Err(DxfError::MutationError(format!(
                "Mirror is unsupported for DXF entity {:?}",
                other
            )));
        }
    }
    Ok(())
}

fn create_offset_entity(
    ent: &Entity,
    d_raw: f64,
    side_point: Option<[f64; 2]>,
) -> Result<Entity, DxfError> {
    let mut cloned = ent.clone();
    match &mut cloned.specific {
        EntityType::Line(l) => {
            let dx = l.p2.x - l.p1.x;
            let dy = l.p2.y - l.p1.y;
            let len = dx.hypot(dy);
            if len <= 1e-9 {
                return Err(DxfError::MutationError(
                    "cannot offset zero-length LINE".into(),
                ));
            }
            // Left normal (-dy/len, dx/len)
            let mut nx = -dy / len;
            let mut ny = dx / len;
            let mag = d_raw.abs();
            if let Some(sp) = side_point {
                let side_dot = (sp[0] - l.p1.x) * nx + (sp[1] - l.p1.y) * ny;
                if side_dot < 0.0 {
                    nx = -nx;
                    ny = -ny;
                }
            } else if d_raw < 0.0 {
                nx = -nx;
                ny = -ny;
            }
            l.p1.x += nx * mag;
            l.p1.y += ny * mag;
            l.p2.x += nx * mag;
            l.p2.y += ny * mag;
        }
        EntityType::Circle(c) => {
            let delta = if let Some(sp) = side_point {
                let dist = (sp[0] - c.center.x).hypot(sp[1] - c.center.y);
                if dist >= c.radius {
                    d_raw.abs()
                } else {
                    -d_raw.abs()
                }
            } else {
                d_raw
            };
            let new_r = c.radius + delta;
            if new_r <= 1e-9 {
                return Err(DxfError::MutationError(format!(
                    "circle offset produced invalid non-positive radius {new_r}"
                )));
            }
            c.radius = new_r;
        }
        EntityType::Arc(a) => {
            let delta = if let Some(sp) = side_point {
                let dist = (sp[0] - a.center.x).hypot(sp[1] - a.center.y);
                if dist >= a.radius {
                    d_raw.abs()
                } else {
                    -d_raw.abs()
                }
            } else {
                d_raw
            };
            let new_r = a.radius + delta;
            if new_r <= 1e-9 {
                return Err(DxfError::MutationError(format!(
                    "arc offset produced invalid non-positive radius {new_r}"
                )));
            }
            a.radius = new_r;
        }
        other => {
            return Err(DxfError::MutationError(format!(
                "Offset is currently supported for LINE, CIRCLE, ARC; got {:?}",
                other
            )));
        }
    }
    Ok(cloned)
}

fn dxf_specific_type_name(specific: &EntityType) -> &'static str {
    match specific {
        EntityType::Line(_) => "LINE",
        EntityType::Circle(_) => "CIRCLE",
        EntityType::Arc(_) => "ARC",
        EntityType::LwPolyline(_) => "LWPOLYLINE",
        EntityType::Polyline(_) => "POLYLINE",
        EntityType::Vertex(_) => "VERTEX",
        EntityType::Seqend(_) => "SEQEND",
        EntityType::Text(_) => "TEXT",
        EntityType::MText(_) => "MTEXT",
        EntityType::Insert(_) => "INSERT",
        EntityType::Attribute(_) => "ATTRIB",
        EntityType::AttributeDefinition(_) => "ATTDEF",
        EntityType::ModelPoint(_) => "POINT",
        EntityType::RotatedDimension(_)
        | EntityType::RadialDimension(_)
        | EntityType::DiameterDimension(_)
        | EntityType::AngularThreePointDimension(_)
        | EntityType::OrdinateDimension(_) => "DIMENSION",
        EntityType::Spline(_) => "SPLINE",
        EntityType::Ellipse(_) => "ELLIPSE",
        EntityType::Face3D(_) => "3DFACE",
        EntityType::Solid3D(_) => "3DSOLID",
        EntityType::ProxyEntity(_) => "ACAD_PROXY_ENTITY",
        EntityType::Body(_) => "BODY",
        EntityType::Region(_) => "REGION",
        EntityType::Ray(_) => "RAY",
        EntityType::XLine(_) => "XLINE",
        EntityType::Wipeout(_) => "WIPEOUT",
        EntityType::Leader(_) => "LEADER",
        EntityType::MLine(_) => "MLINE",
        EntityType::Solid(_) => "SOLID",
        EntityType::Trace(_) => "TRACE",
        EntityType::Tolerance(_) => "TOLERANCE",
        EntityType::Helix(_) => "HELIX",
        EntityType::Light(_) => "LIGHT",
        EntityType::Shape(_) => "SHAPE",
        EntityType::OleFrame(_) => "OLEFRAME",
        EntityType::Ole2Frame(_) => "OLE2FRAME",
        EntityType::ArcAlignedText(_) => "ARCALIGNEDTEXT",
        EntityType::RText(_) => "RTEXT",
        EntityType::DgnUnderlay(_) => "DGNUNDERLAY",
        EntityType::DwfUnderlay(_) => "DWFUNDERLAY",
        EntityType::PdfUnderlay(_) => "PDFUNDERLAY",
        _ => "OTHER_UNSUPPORTED",
    }
}

fn format_single_raw_entity(
    entity_type: &str,
    pairs: &[crate::raw_scan::DxfRawCodePair],
    eol: &str,
) -> String {
    let mut out = format!("  0{eol}{entity_type}{eol}");
    for pair in pairs {
        out.push_str(&format!("{:>3}{eol}{}{eol}", pair.code, pair.value));
    }
    out
}

fn build_ordered_container_replacement(
    source_text: &str,
    serialized_chunks: &[(Option<String>, usize, usize)],
    raw_hatches: &[RawHatchEntity],
    raw_unsupported: &[RawPreservedEntity],
    order_tokens: &[DxfOrderedEntityToken],
    is_block_container: bool,
    eol: &str,
) -> String {
    let mut orig_seq_by_handle: BTreeMap<String, usize> = BTreeMap::new();
    let mut orig_fallback_struct_seqs: Vec<usize> = Vec::new();
    for tok in order_tokens {
        let is_raw = tok.entity_type.eq_ignore_ascii_case("HATCH")
            || tok.support_class == DxfEntitySupportClass::UnsupportedRawPreserved;
        if let Some(ref h) = tok.handle {
            if !(is_block_container && !is_raw) {
                orig_seq_by_handle.insert(normalize_handle(h), tok.sequence_index);
            }
        }
        if !is_raw && (is_block_container || tok.handle.is_none()) {
            orig_fallback_struct_seqs.push(tok.sequence_index);
        }
    }

    // Sort key: (is_new_group, sequence_or_new_index, source_tie_breaker)
    let mut ordered: Vec<((u8, usize, usize), String)> =
        Vec::with_capacity(serialized_chunks.len() + raw_hatches.len() + raw_unsupported.len());
    let mut unhandled_idx = 0usize;
    let mut new_idx = 0usize;

    for (chunk_idx, (handle_opt, start, end)) in serialized_chunks.iter().enumerate() {
        let raw_slice = &source_text[*start..*end];
        let key = if let Some(ref h) = handle_opt {
            let norm = normalize_handle(h);
            if let Some(&seq) = orig_seq_by_handle.get(&norm) {
                (0u8, seq, 0usize)
            } else if unhandled_idx < orig_fallback_struct_seqs.len() {
                let seq = orig_fallback_struct_seqs[unhandled_idx];
                unhandled_idx += 1;
                (0u8, seq, 0usize)
            } else {
                let idx = new_idx;
                new_idx += 1;
                (1u8, idx, chunk_idx)
            }
        } else if unhandled_idx < orig_fallback_struct_seqs.len() {
            let seq = orig_fallback_struct_seqs[unhandled_idx];
            unhandled_idx += 1;
            (0u8, seq, 0usize)
        } else {
            let idx = new_idx;
            new_idx += 1;
            (1u8, idx, chunk_idx)
        };
        ordered.push((key, raw_slice.to_string()));
    }

    for (tie, h) in raw_hatches.iter().enumerate() {
        let key = if h.sequence_index != usize::MAX {
            (0u8, h.sequence_index, tie + 1)
        } else {
            let idx = new_idx;
            new_idx += 1;
            (1u8, idx, tie + 1)
        };
        ordered.push((key, format_single_raw_entity("HATCH", &h.raw_pairs, eol)));
    }

    for (tie, u) in raw_unsupported.iter().enumerate() {
        let key = if u.sequence_index != usize::MAX {
            (0u8, u.sequence_index, tie + 1000)
        } else {
            let idx = new_idx;
            new_idx += 1;
            (1u8, idx, tie + 1000)
        };
        ordered.push((
            key,
            format_single_raw_entity(&u.entity_type, &u.raw_pairs, eol),
        ));
    }

    ordered.sort_by_key(|item| item.0);
    let mut joined = String::new();
    for (_, chunk) in ordered {
        joined.push_str(&chunk);
    }
    joined
}

struct PreservedSerializeContext<'a> {
    raw_hatches: &'a [RawHatchEntity],
    raw_unsupported: &'a [RawPreservedEntity],
    block_hatches: &'a BTreeMap<String, Vec<RawHatchEntity>>,
    block_unsupported: &'a BTreeMap<String, Vec<RawPreservedEntity>>,
    model_order: &'a [DxfOrderedEntityToken],
    block_order: &'a BTreeMap<String, Vec<DxfOrderedEntityToken>>,
    layer_flags: &'a BTreeMap<String, crate::raw_scan::RawLayerMeta>,
}

fn serialize_drawing_with_preserved(
    drawing: &Drawing,
    ctx: &PreservedSerializeContext<'_>,
) -> Result<Vec<u8>, DxfError> {
    let PreservedSerializeContext {
        raw_hatches,
        raw_unsupported,
        block_hatches,
        block_unsupported,
        model_order,
        block_order,
        layer_flags,
    } = *ctx;
    // Strip any `dxf` 0.6.2-recognized-but-unhandled entities before calling `drawing.save`
    // so our lossless raw records are never duplicated or degraded by stub serializers.
    let mut drawing_for_save = drawing.clone();
    let keep_entity = |e: &Entity| {
        classify_dxf_entity(dxf_specific_type_name(&e.specific), true)
            != DxfEntitySupportClass::UnsupportedRawPreserved
    };
    let remove_indices: Vec<usize> = drawing_for_save
        .entities()
        .enumerate()
        .filter(|(_, e)| !keep_entity(e))
        .map(|(i, _)| i)
        .collect();
    for idx in remove_indices.into_iter().rev() {
        let _ = drawing_for_save.remove_entity(idx);
    }
    for b in drawing_for_save.blocks_mut() {
        b.entities.retain(keep_entity);
    }

    let mut out = Vec::new();
    drawing_for_save.save(&mut out)?;
    let _ = MAX_DXF_QUERY_LIMIT;
    let mut text = String::from_utf8(out)
        .map_err(|e| DxfError::ExportError(format!("saved DXF was not valid UTF-8: {e}")))?;
    text = strip_bogus_attribute_empty_mtext(&text);

    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };

    // Collect (start_byte, end_byte, replacement) spans across BLOCKS and ENTITIES, then replace in reverse offset order.
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();

    if !raw_hatches.is_empty()
        || !raw_unsupported.is_empty()
        || !block_hatches.is_empty()
        || !block_unsupported.is_empty()
    {
        let mut line_offsets = Vec::new();
        let mut offset = 0usize;
        for chunk in text.split_inclusive('\n') {
            line_offsets.push((offset, chunk.trim()));
            offset += chunk.len();
        }

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Sec {
            None,
            Blocks,
            Entities,
        }
        let mut sec = Sec::None;
        let mut cur_block_name: Option<String> = None;
        let mut reading_block_header = false;
        let mut container_body_start: Option<usize> = None;
        let mut container_chunks: Vec<(Option<String>, usize, usize)> = Vec::new();
        let mut cur_chunk_start: Option<usize> = None;
        let mut cur_chunk_handle: Option<String> = None;
        let mut cur_in_subentity = false;
        let mut entities_endsec_seen = false;

        let flush_chunk =
            |cur_start: &mut Option<usize>,
             cur_handle: &mut Option<String>,
             cur_sub: &mut bool,
             end_pos: usize,
             chunks: &mut Vec<(Option<String>, usize, usize)>| {
                if let Some(cs) = cur_start.take() {
                    chunks.push((cur_handle.take(), cs, end_pos));
                }
                *cur_handle = None;
                *cur_sub = false;
            };

        let mut i = 0usize;
        while i + 1 < line_offsets.len() {
            let code_pos = line_offsets[i].0;
            let code = line_offsets[i].1;
            let val = line_offsets[i + 1].1;
            i += 2;

            if code == "0" && val == "SECTION" {
                continue;
            }
            if code == "2" && sec == Sec::None {
                match val {
                    "BLOCKS" => {
                        sec = Sec::Blocks;
                        cur_block_name = None;
                        reading_block_header = false;
                        container_body_start = None;
                        container_chunks.clear();
                    }
                    "ENTITIES" => {
                        sec = Sec::Entities;
                        container_body_start = line_offsets.get(i).map(|x| x.0);
                        container_chunks.clear();
                        cur_chunk_start = None;
                        cur_chunk_handle = None;
                        cur_in_subentity = false;
                    }
                    _ => {}
                }
                continue;
            }
            if code == "0" && val == "ENDSEC" {
                flush_chunk(
                    &mut cur_chunk_start,
                    &mut cur_chunk_handle,
                    &mut cur_in_subentity,
                    code_pos,
                    &mut container_chunks,
                );
                if sec == Sec::Entities {
                    entities_endsec_seen = true;
                    if !raw_hatches.is_empty() || !raw_unsupported.is_empty() {
                        let start_pos = container_body_start.unwrap_or(code_pos);
                        let rep = build_ordered_container_replacement(
                            &text,
                            &container_chunks,
                            raw_hatches,
                            raw_unsupported,
                            model_order,
                            false,
                            eol,
                        );
                        replacements.push((start_pos, code_pos, rep));
                    }
                    break;
                }
                sec = Sec::None;
                cur_block_name = None;
                reading_block_header = false;
                container_body_start = None;
                container_chunks.clear();
                continue;
            }

            if sec == Sec::Blocks {
                if code == "0" && val == "BLOCK" {
                    cur_block_name = Some(String::new());
                    reading_block_header = true;
                    container_body_start = None;
                    container_chunks.clear();
                    cur_chunk_start = None;
                    cur_chunk_handle = None;
                    cur_in_subentity = false;
                    continue;
                }
                if reading_block_header {
                    if code == "2" && cur_block_name.as_deref() == Some("") {
                        cur_block_name = Some(val.to_string());
                        continue;
                    }
                    if code == "0" {
                        reading_block_header = false;
                        container_body_start = Some(code_pos);
                        // Fall through to handle either ENDBLK or the first entity inside the block.
                    } else {
                        continue;
                    }
                }
                if cur_block_name.is_some() {
                    if code == "0" && val == "ENDBLK" {
                        flush_chunk(
                            &mut cur_chunk_start,
                            &mut cur_chunk_handle,
                            &mut cur_in_subentity,
                            code_pos,
                            &mut container_chunks,
                        );
                        if let Some(ref bname) = cur_block_name {
                            let bh = block_hatches.get(bname).map(Vec::as_slice).unwrap_or(&[]);
                            let bu = block_unsupported
                                .get(bname)
                                .map(Vec::as_slice)
                                .unwrap_or(&[]);
                            if !bh.is_empty() || !bu.is_empty() {
                                let start_pos = container_body_start.unwrap_or(code_pos);
                                let border =
                                    block_order.get(bname).map(Vec::as_slice).unwrap_or(&[]);
                                let rep = build_ordered_container_replacement(
                                    &text,
                                    &container_chunks,
                                    bh,
                                    bu,
                                    border,
                                    true,
                                    eol,
                                );
                                replacements.push((start_pos, code_pos, rep));
                            }
                        }
                        cur_block_name = None;
                        container_body_start = None;
                        container_chunks.clear();
                    } else if code == "0" {
                        let upper = val.to_ascii_uppercase();
                        if matches!(upper.as_str(), "VERTEX" | "ATTRIB" | "SEQEND") {
                            cur_in_subentity = true;
                        } else {
                            flush_chunk(
                                &mut cur_chunk_start,
                                &mut cur_chunk_handle,
                                &mut cur_in_subentity,
                                code_pos,
                                &mut container_chunks,
                            );
                            cur_chunk_start = Some(code_pos);
                        }
                    } else if !cur_in_subentity
                        && code == "5"
                        && !val.is_empty()
                        && cur_chunk_handle.is_none()
                    {
                        cur_chunk_handle = Some(normalize_handle(val));
                    }
                }
            } else if sec == Sec::Entities {
                if code == "0" {
                    let upper = val.to_ascii_uppercase();
                    if matches!(upper.as_str(), "VERTEX" | "ATTRIB" | "SEQEND") {
                        cur_in_subentity = true;
                    } else {
                        flush_chunk(
                            &mut cur_chunk_start,
                            &mut cur_chunk_handle,
                            &mut cur_in_subentity,
                            code_pos,
                            &mut container_chunks,
                        );
                        cur_chunk_start = Some(code_pos);
                    }
                } else if !cur_in_subentity
                    && code == "5"
                    && !val.is_empty()
                    && cur_chunk_handle.is_none()
                {
                    cur_chunk_handle = Some(normalize_handle(val));
                }
            }
        }

        if (!raw_hatches.is_empty() || !raw_unsupported.is_empty()) && !entities_endsec_seen {
            return Err(DxfError::ExportError(
                "failed to locate ENTITIES ENDSEC marker while preserving raw DXF entities".into(),
            ));
        }
    }

    replacements.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (start_pos, end_pos, payload) in replacements {
        text.replace_range(start_pos..end_pos, &payload);
    }

    // Preserve layer frozen/locked flags (70) when known from source scan
    if !layer_flags.is_empty() {
        text = restore_layer_flags_in_dxf_text(&text, layer_flags);
    }

    Ok(text.into_bytes())
}

fn restore_layer_flags_in_dxf_text(
    text: &str,
    layer_flags: &BTreeMap<String, crate::raw_scan::RawLayerMeta>,
) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() < 4 {
        return text.to_string();
    }
    let mut out = Vec::with_capacity(lines.len() + layer_flags.len() * 2);
    let mut in_layer = false;
    let mut cur_layer_name: Option<String> = None;
    let mut saw_70_for_layer = false;
    let mut saw_370_for_layer = false;
    let mut i = 0usize;
    while i + 1 < lines.len() {
        let c = lines[i].trim();
        let v = lines[i + 1].trim();
        if c == "0" && v == "LAYER" {
            if in_layer {
                if let Some(ref ln) = cur_layer_name {
                    if let Some(meta) = layer_flags.get(ln) {
                        if !saw_70_for_layer && meta.flags != 0 {
                            out.push(" 70".to_string());
                            out.push(meta.flags.to_string());
                        }
                        if !saw_370_for_layer {
                            if let Some(lw) = meta.lineweight_raw {
                                out.push("370".to_string());
                                out.push(lw.to_string());
                            }
                        }
                    }
                }
            }
            in_layer = true;
            cur_layer_name = None;
            saw_70_for_layer = false;
            saw_370_for_layer = false;
            out.push(lines[i].to_string());
            out.push(lines[i + 1].to_string());
            i += 2;
            continue;
        }
        if in_layer && c == "0" {
            if let Some(ref ln) = cur_layer_name {
                if let Some(meta) = layer_flags.get(ln) {
                    if !saw_70_for_layer && meta.flags != 0 {
                        out.push(" 70".to_string());
                        out.push(meta.flags.to_string());
                    }
                    if !saw_370_for_layer {
                        if let Some(lw) = meta.lineweight_raw {
                            out.push("370".to_string());
                            out.push(lw.to_string());
                        }
                    }
                }
            }
            in_layer = false;
            cur_layer_name = None;
            out.push(lines[i].to_string());
            out.push(lines[i + 1].to_string());
            i += 2;
            continue;
        }
        if in_layer && c == "2" {
            cur_layer_name = Some(v.to_string());
        } else if in_layer && c == "70" {
            saw_70_for_layer = true;
            if let Some(ref ln) = cur_layer_name {
                if let Some(meta) = layer_flags.get(ln) {
                    out.push(lines[i].to_string());
                    out.push(meta.flags.to_string());
                    i += 2;
                    continue;
                }
            }
        } else if in_layer && c == "370" {
            saw_370_for_layer = true;
            if let Some(ref ln) = cur_layer_name {
                if let Some(meta) = layer_flags.get(ln) {
                    if let Some(lw) = meta.lineweight_raw {
                        out.push(lines[i].to_string());
                        out.push(lw.to_string());
                        i += 2;
                        continue;
                    }
                }
            }
        }
        out.push(lines[i].to_string());
        out.push(lines[i + 1].to_string());
        i += 2;
    }
    if lines.len() % 2 == 1 {
        out.push(lines[lines.len() - 1].to_string());
    }
    let mut joined = out.join("\n");
    if text.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

/// Removes empty `0/MTEXT` sub-records (`handle == 0`/missing and no non-empty text) that `dxf` 0.6.2
/// unconditionally emits after `ATTRIB` and `ATTDEF`, which otherwise split `INSERT..SEQEND` chunks
/// and corrupt entity roundtrips on sequential `apply_dxf_batch` mutations.
fn strip_bogus_attribute_empty_mtext(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() < 4 {
        return text.to_string();
    }
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    let mut prev_ent_type = String::new();
    let mut i = 0usize;
    while i + 1 < lines.len() {
        let code = lines[i].trim();
        let val = lines[i + 1].trim();
        if code == "0" {
            let upper = val.to_ascii_uppercase();
            if upper == "MTEXT" && matches!(prev_ent_type.as_str(), "ATTRIB" | "ATTDEF") {
                let mut j = i + 2;
                let mut has_nonzero_handle = false;
                let mut has_nonempty_text = false;
                while j + 1 < lines.len() {
                    let c = lines[j].trim();
                    let v = lines[j + 1].trim();
                    if c == "0" {
                        break;
                    }
                    if c == "5" && !v.is_empty() && v != "0" {
                        has_nonzero_handle = true;
                    }
                    if matches!(c, "1" | "3") && !v.is_empty() {
                        has_nonempty_text = true;
                    }
                    j += 2;
                }
                if !has_nonzero_handle && !has_nonempty_text {
                    i = j;
                    continue;
                }
            }
            prev_ent_type = upper;
        }
        out.push(lines[i]);
        out.push(lines[i + 1]);
        i += 2;
    }
    if lines.len() % 2 == 1 {
        out.push(lines[lines.len() - 1]);
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut joined = out.join(eol);
    if text.ends_with('\n') {
        joined.push_str(eol);
    }
    joined
}

fn is_protected_layer(name: &str) -> bool {
    name.eq_ignore_ascii_case("0") || name.eq_ignore_ascii_case("DEFPOINTS")
}

fn validate_symbol_name(name: &str, field: &str) -> Result<(), DxfError> {
    const FORBIDDEN: &[char] = &['<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', ',', '='];
    if name.trim().is_empty() || name.len() > 255 || name.chars().any(|c| FORBIDDEN.contains(&c)) {
        return Err(DxfError::MutationError(format!(
            "ERR_INVALID_SYMBOL_NAME: {field} ('{name}') must be 1..=255 chars and free of forbidden AutoCAD symbol characters"
        )));
    }
    Ok(())
}

fn parse_insunits_str(raw: &str) -> Result<Units, DxfError> {
    match raw.to_ascii_lowercase().as_str() {
        "unitless" => Ok(Units::Unitless),
        "inches" => Ok(Units::Inches),
        "feet" => Ok(Units::Feet),
        "miles" => Ok(Units::Miles),
        "millimeters" => Ok(Units::Millimeters),
        "centimeters" => Ok(Units::Centimeters),
        "meters" => Ok(Units::Meters),
        "kilometers" => Ok(Units::Kilometers),
        _ => Err(DxfError::MutationError(format!(
            "ERR_INVALID_UNITS: unsupported insunits '{raw}'"
        ))),
    }
}

fn validate_allowed_sysvar_update(key: &str, val: &serde_json::Value) -> Result<(), DxfError> {
    let Some((_, expected_type, min_v, max_v)) = ALLOWED_DRAFTING_SYSVARS
        .iter()
        .find(|(k, _, _, _)| k.eq_ignore_ascii_case(key))
        .copied()
    else {
        return Err(DxfError::MutationError(format!(
            "ERR_FORBIDDEN_SYSVAR: system variable '{key}' is not in ALLOWED_DRAFTING_SYSVARS"
        )));
    };
    match expected_type {
        "string" => {
            if val.as_str().is_none_or(|s| s.trim().is_empty()) {
                return Err(DxfError::MutationError(format!(
                    "SysVar '{key}' requires a non-empty string value"
                )));
            }
        }
        "int" => {
            let num = val.as_f64().ok_or_else(|| {
                DxfError::MutationError(format!("SysVar '{key}' requires an integer value"))
            })?;
            if !num.is_finite() || (num - num.round()).abs() > 1e-9 {
                return Err(DxfError::MutationError(format!(
                    "SysVar '{key}' requires an integer value"
                )));
            }
            if min_v.is_some_and(|mn| num < mn) || max_v.is_some_and(|mx| num > mx) {
                return Err(DxfError::MutationError(format!(
                    "SysVar '{key}' value {num} outside allowed bounds"
                )));
            }
        }
        _ => {
            let num = val.as_f64().ok_or_else(|| {
                DxfError::MutationError(format!("SysVar '{key}' requires a finite numeric value"))
            })?;
            if !num.is_finite()
                || min_v.is_some_and(|mn| num < mn)
                || max_v.is_some_and(|mx| num > mx)
            {
                return Err(DxfError::MutationError(format!(
                    "SysVar '{key}' value {num} outside allowed bounds"
                )));
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_units_and_limits(
    drawing: &mut Drawing,
    inv_scale: f64,
    insunits: Option<&str>,
    measurement_system: Option<&str>,
    linear_display_format: Option<i32>,
    linear_precision: Option<i16>,
    angular_display_format: Option<i32>,
    angular_precision: Option<i16>,
    limits_min_m: Option<[f64; 2]>,
    limits_max_m: Option<[f64; 2]>,
    limcheck: Option<bool>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    if let Some(u) = insunits {
        drawing.header.default_drawing_units = parse_insunits_str(u)?;
    }
    if let Some(ms) = measurement_system {
        drawing.header.drawing_units = match ms {
            "Metric" => DrawingUnits::Metric,
            _ => DrawingUnits::English,
        };
    }
    if let Some(lf) = linear_display_format {
        drawing.header.unit_format = match lf {
            1 => UnitFormat::Scientific,
            2 => UnitFormat::Decimal,
            3 => UnitFormat::Engineering,
            4 => UnitFormat::Architectural,
            _ => UnitFormat::Fractional,
        };
    }
    if let Some(lp) = linear_precision {
        drawing.header.unit_precision = lp;
    }
    if let Some(af) = angular_display_format {
        drawing.header.angle_unit_format = match af {
            1 => AngleFormat::DegreesMinutesSeconds,
            2 => AngleFormat::Gradians,
            3 => AngleFormat::Radians,
            4 => AngleFormat::SurveyorsUnits,
            _ => AngleFormat::DecimalDegrees,
        };
    }
    if let Some(ap) = angular_precision {
        drawing.header.angle_unit_precision = ap;
    }
    if let Some(mn) = limits_min_m {
        drawing.header.minimum_drawing_limits =
            Point::new(mn[0] * inv_scale, mn[1] * inv_scale, 0.0);
    }
    if let Some(mx) = limits_max_m {
        drawing.header.maximum_drawing_limits =
            Point::new(mx[0] * inv_scale, mx[1] * inv_scale, 0.0);
    }
    if let Some(lc) = limcheck {
        drawing.header.use_limits_checking = lc;
    }
    modified.push("HEADER:UNITS_AND_LIMITS".to_string());
    Ok(())
}

fn exec_sysvars_set(
    drawing: &mut Drawing,
    updates: &BTreeMap<String, serde_json::Value>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    for (k, v) in updates {
        validate_allowed_sysvar_update(k, v)?;
        match k.to_ascii_uppercase().as_str() {
            "LTSCALE" => drawing.header.line_type_scale = v.as_f64().unwrap_or(1.0),
            "CELTSCALE" => {
                drawing.header.current_entity_line_type_scale = v.as_f64().unwrap_or(1.0)
            }
            "PSLTSCALE" => {
                drawing.header.scale_line_types_in_paperspace = v.as_i64().unwrap_or(0) != 0;
            }
            "DIMSCALE" => drawing.header.dimensioning_scale_factor = v.as_f64().unwrap_or(1.0),
            "TEXTSIZE" => drawing.header.default_text_height = v.as_f64().unwrap_or(2.5),
            "MIRRTEXT" => drawing.header.mirror_text = v.as_i64().unwrap_or(0) != 0,
            "PDMODE" => drawing.header.point_display_mode = v.as_i64().unwrap_or(0) as i32,
            "PDSIZE" => drawing.header.point_display_size = v.as_f64().unwrap_or(0.0),
            "FILLMODE" => drawing.header.fill_mode_on = v.as_i64().unwrap_or(1) != 0,
            "PLINEWID" => drawing.header.default_polyline_width = v.as_f64().unwrap_or(0.0),
            "ORTHOMODE" => drawing.header.draw_orthogonal_lines = v.as_i64().unwrap_or(0) != 0,
            "OSMODE" => drawing.header.object_snap_flags = v.as_i64().unwrap_or(0) as i32,
            "MSLTSCALE" | "ANNOALLVISIBLE" | "CANNOSCALE" => {
                // Header extension sysvars supported cleanly without failure in DXF,
                // natively enforced in AutoCAD .NET.
            }
            _ => {}
        }
        modified.push(format!("SYSVAR:{}", k.to_ascii_uppercase()));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_layer_rename(
    drawing: &mut Drawing,
    raw_hatches: &mut [RawHatchEntity],
    raw_unsupported: &mut [RawPreservedEntity],
    block_hatches: &mut BTreeMap<String, Vec<RawHatchEntity>>,
    block_unsupported: &mut BTreeMap<String, Vec<RawPreservedEntity>>,
    layer_flags: &mut BTreeMap<String, crate::raw_scan::RawLayerMeta>,
    old_name: &str,
    new_name: &str,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    if is_protected_layer(old_name) {
        return Err(DxfError::MutationError(format!(
            "ERR_PROTECTED_LAYER: layer '{old_name}' cannot be renamed"
        )));
    }
    if drawing
        .layers()
        .any(|l| l.name.eq_ignore_ascii_case(new_name))
    {
        return Err(DxfError::MutationError(format!(
            "LayerRename target '{new_name}' already exists"
        )));
    }
    let layer = drawing
        .layers_mut()
        .find(|l| l.name.eq_ignore_ascii_case(old_name))
        .ok_or_else(|| {
            DxfError::MutationError(format!("LayerRename source '{old_name}' not found"))
        })?;
    let actual_old = layer.name.clone();
    layer.name = new_name.to_string();

    if drawing
        .header
        .current_layer
        .eq_ignore_ascii_case(&actual_old)
    {
        drawing.header.current_layer = new_name.to_string();
    }
    if let Some(meta) = layer_flags.remove(&actual_old) {
        layer_flags.insert(new_name.to_string(), meta);
    }
    for e in drawing.entities_mut() {
        if e.common.layer.eq_ignore_ascii_case(&actual_old) {
            e.common.layer = new_name.to_string();
        }
    }
    for b in drawing.blocks_mut() {
        for e in &mut b.entities {
            if e.common.layer.eq_ignore_ascii_case(&actual_old) {
                e.common.layer = new_name.to_string();
            }
        }
    }
    for h in raw_hatches.iter_mut() {
        if h.layer.eq_ignore_ascii_case(&actual_old) {
            h.layer = new_name.to_string();
        }
    }
    for u in raw_unsupported.iter_mut() {
        if u.layer.eq_ignore_ascii_case(&actual_old) {
            u.layer = new_name.to_string();
        }
    }
    for hs in block_hatches.values_mut() {
        for h in hs {
            if h.layer.eq_ignore_ascii_case(&actual_old) {
                h.layer = new_name.to_string();
            }
        }
    }
    for us in block_unsupported.values_mut() {
        for u in us {
            if u.layer.eq_ignore_ascii_case(&actual_old) {
                u.layer = new_name.to_string();
            }
        }
    }
    modified.push(format!("LAYER:{new_name}"));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_layer_merge(
    drawing: &mut Drawing,
    raw_hatches: &mut [RawHatchEntity],
    raw_unsupported: &mut [RawPreservedEntity],
    block_hatches: &mut BTreeMap<String, Vec<RawHatchEntity>>,
    block_unsupported: &mut BTreeMap<String, Vec<RawPreservedEntity>>,
    layer_flags: &mut BTreeMap<String, crate::raw_scan::RawLayerMeta>,
    source_layers: &[String],
    target_layer: &str,
    delete_merged_layers: bool,
    skip_locked_layers: bool,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let canonical_target = drawing
        .layers()
        .find(|l| l.name.eq_ignore_ascii_case(target_layer))
        .map(|l| l.name.clone())
        .ok_or_else(|| {
            DxfError::MutationError(format!("LayerMerge target '{target_layer}' not found"))
        })?;

    for src in source_layers {
        if is_protected_layer(src) {
            return Err(DxfError::MutationError(format!(
                "ERR_PROTECTED_LAYER: layer '{src}' cannot be merged"
            )));
        }
        let locked = layer_flags.get(src).is_some_and(|m| m.is_locked);
        if locked && !skip_locked_layers {
            return Err(DxfError::MutationError(format!(
                "LayerMerge source '{src}' is locked and skip_locked_layers=false"
            )));
        }
        if locked && skip_locked_layers {
            continue;
        }
        if drawing.header.current_layer.eq_ignore_ascii_case(src) && delete_merged_layers {
            drawing.header.current_layer = canonical_target.clone();
        }
        for e in drawing.entities_mut() {
            if e.common.layer.eq_ignore_ascii_case(src) {
                e.common.layer = canonical_target.clone();
            }
        }
        for b in drawing.blocks_mut() {
            for e in &mut b.entities {
                if e.common.layer.eq_ignore_ascii_case(src) {
                    e.common.layer = canonical_target.clone();
                }
            }
        }
        for h in raw_hatches.iter_mut() {
            if h.layer.eq_ignore_ascii_case(src) {
                h.layer = canonical_target.clone();
            }
        }
        for u in raw_unsupported.iter_mut() {
            if u.layer.eq_ignore_ascii_case(src) {
                u.layer = canonical_target.clone();
            }
        }
        for hs in block_hatches.values_mut() {
            for h in hs {
                if h.layer.eq_ignore_ascii_case(src) {
                    h.layer = canonical_target.clone();
                }
            }
        }
        for us in block_unsupported.values_mut() {
            for u in us {
                if u.layer.eq_ignore_ascii_case(src) {
                    u.layer = canonical_target.clone();
                }
            }
        }
        if delete_merged_layers {
            let rem_idx = drawing
                .layers()
                .position(|l| l.name.eq_ignore_ascii_case(src));
            if let Some(idx) = rem_idx {
                if let Some(removed) = drawing.remove_layer(idx) {
                    layer_flags.remove(&removed.name);
                }
            }
        }
        modified.push(format!("LAYER:{canonical_target}"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_layer_clone_or_set_current(
    drawing: &mut Drawing,
    raw_hatches: &[RawHatchEntity],
    raw_unsupported: &[RawPreservedEntity],
    layer_flags: &mut BTreeMap<String, crate::raw_scan::RawLayerMeta>,
    sub_action: &str,
    target_layer: &str,
    source_layer: Option<&str>,
    make_current: bool,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    match sub_action {
        "clone_layer" => {
            let src = source_layer.ok_or_else(|| {
                DxfError::MutationError("clone_layer requires source_layer".into())
            })?;
            let src_layer = drawing
                .layers()
                .find(|l| l.name.eq_ignore_ascii_case(src))
                .cloned()
                .ok_or_else(|| {
                    DxfError::MutationError(format!("Source layer '{src}' not found"))
                })?;
            if drawing
                .layers()
                .any(|l| l.name.eq_ignore_ascii_case(target_layer))
            {
                return Err(DxfError::MutationError(format!(
                    "Target layer '{target_layer}' already exists"
                )));
            }
            let mut cloned = src_layer;
            cloned.name = target_layer.to_string();
            drawing.add_layer(cloned);
            if let Some(meta) = layer_flags.get(src).cloned() {
                layer_flags.insert(target_layer.to_string(), meta);
            }
            if make_current {
                drawing.header.current_layer = target_layer.to_string();
            }
            modified.push(format!("LAYER:{target_layer}"));
        }
        "set_current" => {
            let actual = drawing
                .layers()
                .find(|l| l.name.eq_ignore_ascii_case(target_layer))
                .map(|l| l.name.clone())
                .ok_or_else(|| {
                    DxfError::MutationError(format!("Layer '{target_layer}' not found"))
                })?;
            drawing.header.current_layer = actual.clone();
            modified.push(format!("CLAYER:{actual}"));
        }
        "delete_empty" => {
            if is_protected_layer(target_layer) {
                return Err(DxfError::MutationError(format!(
                    "ERR_PROTECTED_LAYER: '{target_layer}' cannot be deleted"
                )));
            }
            if drawing
                .header
                .current_layer
                .eq_ignore_ascii_case(target_layer)
            {
                return Err(DxfError::MutationError(format!(
                    "Cannot delete current layer '{target_layer}'"
                )));
            }
            let used_model = drawing
                .entities()
                .any(|e| e.common.layer.eq_ignore_ascii_case(target_layer))
                || raw_hatches
                    .iter()
                    .any(|h| h.layer.eq_ignore_ascii_case(target_layer))
                || raw_unsupported
                    .iter()
                    .any(|u| u.layer.eq_ignore_ascii_case(target_layer));
            let used_blocks = drawing.blocks().any(|b| {
                b.entities
                    .iter()
                    .any(|e| e.common.layer.eq_ignore_ascii_case(target_layer))
            });
            if used_model || used_blocks {
                return Err(DxfError::MutationError(format!(
                    "Layer '{target_layer}' is referenced and not empty"
                )));
            }
            let idx = drawing
                .layers()
                .position(|l| l.name.eq_ignore_ascii_case(target_layer))
                .ok_or_else(|| {
                    DxfError::MutationError(format!("Layer '{target_layer}' not found"))
                })?;
            if let Some(removed) = drawing.remove_layer(idx) {
                layer_flags.remove(&removed.name);
            }
            modified.push(format!("LAYER_DELETED:{target_layer}"));
        }
        _ => {}
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct SavedDxfLayerSnapshotEntry {
    name: String,
    color_index: Option<u8>,
    is_on: bool,
    is_frozen: bool,
    is_locked: bool,
    line_type_name: String,
}

fn exec_layer_state_manage(
    drawing: &mut Drawing,
    layer_flags: &mut BTreeMap<String, crate::raw_scan::RawLayerMeta>,
    state_action: &str,
    state_name: Option<&str>,
    _mask_flags: Option<&[String]>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let prefix = "CEMP_LAYERSTATE:";
    let find_idx = |d: &Drawing, target: &str| {
        d.objects().position(|o| {
            if let ObjectType::XRecordObject(ref xr) = o.specific {
                xr.data_pairs
                    .iter()
                    .any(|p| p.code == 1 && p.value.to_string() == format!("{prefix}{target}"))
            } else {
                false
            }
        })
    };

    match state_action {
        "list" => {
            modified.push("LAYERSTATE:LIST".to_string());
        }
        "save" => {
            let sname = state_name.unwrap_or_default();
            if let Some(idx) = find_idx(drawing, sname) {
                let _ = drawing.remove_object(idx);
            }
            let snap: Vec<SavedDxfLayerSnapshotEntry> = drawing
                .layers()
                .map(|l| {
                    let meta = layer_flags.get(&l.name);
                    SavedDxfLayerSnapshotEntry {
                        name: l.name.clone(),
                        color_index: l.color.index(),
                        is_on: meta.map(|m| m.is_on).unwrap_or(l.is_layer_on),
                        is_frozen: meta.is_some_and(|m| m.is_frozen),
                        is_locked: meta.is_some_and(|m| m.is_locked),
                        line_type_name: l.line_type_name.clone(),
                    }
                })
                .collect();
            let payload = serde_json::to_string(&snap).unwrap_or_else(|_| "[]".into());
            let xr = XRecordObject {
                data_pairs: vec![
                    CodePair::new_str(1, &format!("{prefix}{sname}")),
                    CodePair::new_str(300, &payload),
                ],
                ..Default::default()
            };
            drawing.add_object(Object::new(ObjectType::XRecordObject(xr)));
            modified.push(format!("LAYERSTATE_SAVE:{sname}"));
        }
        "restore" => {
            let sname = state_name.unwrap_or_default();
            let idx = find_idx(drawing, sname).ok_or_else(|| {
                DxfError::MutationError(format!("Layer state '{sname}' not found"))
            })?;
            let payload = match drawing.objects().nth(idx).map(|o| &o.specific) {
                Some(ObjectType::XRecordObject(xr)) => xr
                    .data_pairs
                    .iter()
                    .find(|p| p.code == 300)
                    .map(|p| p.value.to_string())
                    .unwrap_or_else(|| "[]".into()),
                _ => "[]".into(),
            };
            let snap: Vec<SavedDxfLayerSnapshotEntry> =
                serde_json::from_str(&payload).unwrap_or_default();
            for entry in snap {
                if let Some(layer) = drawing
                    .layers_mut()
                    .find(|l| l.name.eq_ignore_ascii_case(&entry.name))
                {
                    if let Some(c) = entry.color_index {
                        layer.color = Color::from_index(c);
                    }
                    layer.is_layer_on = entry.is_on;
                    layer.line_type_name = entry.line_type_name.clone();
                    let meta = layer_flags.entry(layer.name.clone()).or_default();
                    meta.is_on = entry.is_on;
                    meta.is_frozen = entry.is_frozen;
                    meta.is_locked = entry.is_locked;
                    meta.flags = (meta.flags & !0b0101)
                        | (if entry.is_frozen { 1 } else { 0 })
                        | (if entry.is_locked { 4 } else { 0 });
                }
            }
            modified.push(format!("LAYERSTATE_RESTORE:{sname}"));
        }
        "delete" => {
            let sname = state_name.unwrap_or_default();
            if let Some(idx) = find_idx(drawing, sname) {
                let _ = drawing.remove_object(idx);
            }
            modified.push(format!("LAYERSTATE_DELETE:{sname}"));
        }
        _ => {}
    }
    Ok(())
}

fn exec_linetype_load(
    drawing: &mut Drawing,
    linetypes_to_load: &[String],
    list_only: bool,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    if list_only {
        modified.push("LINETYPE:LIST".to_string());
        return Ok(());
    }
    for raw in linetypes_to_load {
        let up = raw.trim().to_ascii_uppercase();
        if up.is_empty() {
            continue;
        }
        if drawing
            .line_types()
            .any(|lt| lt.name.eq_ignore_ascii_case(&up))
        {
            continue;
        }
        let (desc, dashes): (&str, &[f64]) = match up.as_str() {
            "CENTER" => ("Center ____ _ ____ _ ____", &[31.75, -6.35, 6.35, -6.35]),
            "CENTER2" => ("Center (.5x) ____ _ ____", &[19.05, -3.175, 3.175, -3.175]),
            "DASHED" => ("Dashed __ __ __ __ __ __", &[12.7, -6.35]),
            "DASHED2" => ("Dashed (.5x) _ _ _ _ _", &[6.35, -3.175]),
            "HIDDEN" => ("Hidden __ __ __ __ __ __", &[6.35, -3.175]),
            "HIDDEN2" => ("Hidden (.5x) _ _ _ _ _", &[3.175, -1.5875]),
            "DOT" => ("Dot . . . . . . . . . .", &[0.0, -6.35]),
            "DASHDOT" => ("Dash dot __ . __ . __", &[12.7, -6.35, 0.0, -6.35]),
            "PHANTOM" => (
                "Phantom ______  __  __  ______",
                &[31.75, -6.35, 6.35, -6.35, 6.35, -6.35],
            ),
            "CONTINUOUS" => ("Solid line", &[]),
            _ => {
                return Err(DxfError::MutationError(format!(
                    "Unsupported headless DXF linetype '{raw}'; standard ISO/acadiso linetypes or LIVE_AUTOCAD_DOTNET supported"
                )));
            }
        };
        let total: f64 = dashes.iter().map(|d| d.abs()).sum();
        drawing.add_line_type(LineType {
            name: up.clone(),
            description: desc.to_string(),
            element_count: dashes.len() as i32,
            total_pattern_length: total,
            dash_dot_space_lengths: dashes.to_vec(),
            ..Default::default()
        });
        modified.push(format!("LINETYPE:{up}"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_textstyle_manage(
    drawing: &mut Drawing,
    inv_scale: f64,
    style_action: &str,
    style_name: Option<&str>,
    font_file_or_family: Option<&str>,
    fixed_height_m: Option<f64>,
    width_factor: Option<f64>,
    oblique_angle_deg: Option<f64>,
    set_active: bool,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    match style_action {
        "list" => {
            modified.push("TEXTSTYLE:LIST".to_string());
        }
        "create_or_update" => {
            let sname = style_name.unwrap_or("STANDARD");
            let updated_existing = drawing
                .styles_mut()
                .find(|s| s.name.eq_ignore_ascii_case(sname))
                .map(|s| {
                    if let Some(f) = font_file_or_family {
                        s.primary_font_file_name = f.to_string();
                    }
                    if let Some(fh) = fixed_height_m {
                        s.text_height = fh * inv_scale;
                    }
                    if let Some(wf) = width_factor {
                        s.width_factor = wf;
                    }
                    if let Some(oa) = oblique_angle_deg {
                        s.oblique_angle = oa;
                    }
                })
                .is_some();
            if !updated_existing {
                drawing.add_style(Style {
                    name: sname.to_string(),
                    primary_font_file_name: font_file_or_family.unwrap_or("txt.shx").to_string(),
                    text_height: fixed_height_m.map_or(0.0, |v| v * inv_scale),
                    width_factor: width_factor.unwrap_or(1.0),
                    oblique_angle: oblique_angle_deg.unwrap_or(0.0),
                    ..Default::default()
                });
            }
            if set_active {
                drawing.header.text_style = sname.to_string();
            }
            modified.push(format!("TEXTSTYLE:{sname}"));
        }
        "set_current" => {
            let sname = style_name.unwrap_or_default();
            let actual = drawing
                .styles()
                .find(|s| s.name.eq_ignore_ascii_case(sname))
                .map(|s| s.name.clone())
                .ok_or_else(|| DxfError::MutationError(format!("TextStyle '{sname}' not found")))?;
            drawing.header.text_style = actual.clone();
            modified.push(format!("TEXTSTYLE:{actual}"));
        }
        _ => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_dimstyle_manage(
    drawing: &mut Drawing,
    inv_scale: f64,
    style_kind: &str,
    style_action: &str,
    style_name: Option<&str>,
    _text_style_name: Option<&str>,
    overall_scale: Option<f64>,
    text_height_m: Option<f64>,
    arrow_size_m: Option<f64>,
    linear_scale_factor: Option<f64>,
    decimal_places: Option<i16>,
    set_active: bool,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    if style_kind != "dimstyle" {
        if style_action == "list" {
            modified.push(format!("{}:LIST", style_kind.to_ascii_uppercase()));
            return Ok(());
        }
        return Err(DxfError::MutationError(format!(
            "Creating/activating '{style_kind}' requires LIVE_AUTOCAD_DOTNET; headless DXF supports dimstyle and read-only mleaderstyle/tablestyle listing"
        )));
    }
    match style_action {
        "list" => {
            modified.push("DIMSTYLE:LIST".to_string());
        }
        "create_or_update" => {
            let sname = style_name.unwrap_or("STANDARD");
            let updated = drawing
                .dim_styles_mut()
                .find(|d| d.name.eq_ignore_ascii_case(sname))
                .map(|d| {
                    if let Some(os) = overall_scale {
                        d.dimensioning_scale_factor = os;
                    }
                    if let Some(th) = text_height_m {
                        d.dimensioning_text_height = th * inv_scale;
                    }
                    if let Some(a) = arrow_size_m {
                        d.dimensioning_arrow_size = a * inv_scale;
                    }
                    if let Some(lsf) = linear_scale_factor {
                        d.dimension_linear_measurement_scale_factor = lsf;
                    }
                    if let Some(dp) = decimal_places {
                        d.dimension_unit_tolerance_decimal_places = dp;
                    }
                })
                .is_some();
            if !updated {
                drawing.add_dim_style(DimStyle {
                    name: sname.to_string(),
                    dimensioning_scale_factor: overall_scale.unwrap_or(1.0),
                    dimensioning_text_height: text_height_m.map_or(2.5, |v| v * inv_scale),
                    dimensioning_arrow_size: arrow_size_m.map_or(2.5, |v| v * inv_scale),
                    dimension_linear_measurement_scale_factor: linear_scale_factor.unwrap_or(1.0),
                    dimension_unit_tolerance_decimal_places: decimal_places.unwrap_or(2),
                    ..Default::default()
                });
            }
            if set_active {
                drawing.header.dimension_style_name = sname.to_string();
            }
            modified.push(format!("DIMSTYLE:{sname}"));
        }
        "set_current" => {
            let sname = style_name.unwrap_or_default();
            let actual = drawing
                .dim_styles()
                .find(|d| d.name.eq_ignore_ascii_case(sname))
                .map(|d| d.name.clone())
                .ok_or_else(|| DxfError::MutationError(format!("DimStyle '{sname}' not found")))?;
            drawing.header.dimension_style_name = actual.clone();
            modified.push(format!("DIMSTYLE:{actual}"));
        }
        _ => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_block_define(
    drawing: &mut Drawing,
    block_hatches: &mut BTreeMap<String, Vec<RawHatchEntity>>,
    block_unsupported: &mut BTreeMap<String, Vec<RawPreservedEntity>>,
    block_order: &mut BTreeMap<String, Vec<DxfOrderedEntityToken>>,
    layer_flags: &mut BTreeMap<String, crate::raw_scan::RawLayerMeta>,
    scale: f64,
    inv_scale: f64,
    block_name: &str,
    base_point_m: Option<[f64; 3]>,
    source_handles: Option<&[String]>,
    inline_entities: Option<&[DxfMutationOp]>,
    attribute_definitions: Option<&[DxfAttdefSpec]>,
    source_entity_disposition: &str,
    overwrite_existing: bool,
    created: &mut Vec<String>,
    modified: &mut Vec<String>,
    erased: &mut Vec<String>,
) -> Result<(), DxfError> {
    let existing_block_idx = drawing
        .blocks()
        .position(|b| b.name.eq_ignore_ascii_case(block_name));
    if let Some(existing_idx) = existing_block_idx {
        if !overwrite_existing {
            return Err(DxfError::MutationError(format!(
                "Block '{block_name}' already exists and overwrite_existing=false"
            )));
        }
        let _ = drawing.remove_block(existing_idx);
        block_hatches.remove(block_name);
        block_unsupported.remove(block_name);
        block_order.remove(block_name);
    }

    let bp = base_point_m.unwrap_or([0.0, 0.0, 0.0]);
    let bp_raw = pt_raw(&bp, inv_scale);
    let mut blk_entities: Vec<Entity> = Vec::new();
    let mut source_norm_handles = Vec::new();
    let mut next_block_ent_h = drawing
        .entities()
        .map(|e| e.common.handle.0)
        .chain(
            drawing
                .blocks()
                .flat_map(|b| b.entities.iter().map(|e| e.common.handle.0)),
        )
        .max()
        .unwrap_or(0x400)
        .saturating_add(1)
        .max(0x400);

    if let Some(hs) = source_handles {
        for h in hs {
            let nh = normalize_handle(h);
            let found = drawing
                .entities()
                .find(|e| format!("{:X}", e.common.handle.0) == nh)
                .ok_or_else(|| DxfError::MutationError(format!("Source handle '{h}' not found")))?;
            let mut cloned = found.clone();
            cloned.common.handle = dxf::Handle(next_block_ent_h);
            next_block_ent_h = next_block_ent_h.saturating_add(1);
            shift_entity_raw(&mut cloned, -bp_raw.x, -bp_raw.y, -bp_raw.z);
            blk_entities.push(cloned);
            source_norm_handles.push(nh);
        }
    }

    if let Some(inlines) = inline_entities {
        let mut temp_drawing = Drawing::new();
        temp_drawing.header.default_drawing_units = drawing.header.default_drawing_units;
        for l in drawing.layers() {
            if !temp_drawing
                .layers()
                .any(|tl| tl.name.eq_ignore_ascii_case(&l.name))
            {
                temp_drawing.add_layer(l.clone());
            }
        }
        for b in drawing.blocks() {
            if !b.name.eq_ignore_ascii_case("*Model_Space")
                && !b.name.eq_ignore_ascii_case("*Paper_Space")
            {
                temp_drawing.add_block(b.clone());
            }
        }
        let mut dummy_hatches = Vec::new();
        let mut dummy_unsup = Vec::new();
        let mut dummy_bh = BTreeMap::new();
        let mut dummy_bu = BTreeMap::new();
        let mut dummy_bo = BTreeMap::new();
        let mut dummy_lf = layer_flags.clone();
        let mut temp_ctx = ChunkExecContext {
            drawing: &mut temp_drawing,
            raw_hatches: &mut dummy_hatches,
            raw_unsupported: &mut dummy_unsup,
            block_hatches: &mut dummy_bh,
            block_unsupported: &mut dummy_bu,
            block_order: &mut dummy_bo,
            layer_flags: &mut dummy_lf,
            workspace: None,
            scale,
            inv_scale,
        };
        let _ = execute_chunk_ops(&mut temp_ctx, inlines)?;
        for mut e in temp_drawing.entities().cloned() {
            e.common.handle = dxf::Handle(next_block_ent_h);
            next_block_ent_h = next_block_ent_h.saturating_add(1);
            shift_entity_raw(&mut e, -bp_raw.x, -bp_raw.y, -bp_raw.z);
            blk_entities.push(e);
        }
    }

    let mut defaults_for_insert = BTreeMap::new();
    if let Some(attdefs) = attribute_definitions {
        for ad in attdefs {
            let mut flags = 0i32;
            if ad.is_constant.unwrap_or(false) {
                flags |= 2;
            }
            if ad.is_preset.unwrap_or(false) {
                flags |= 8;
            }
            let attdef = AttributeDefinition {
                text_tag: ad.tag.clone(),
                prompt: ad.prompt.clone(),
                value: ad.default_value.clone(),
                location: Point::new(
                    ad.position_m[0] * inv_scale - bp_raw.x,
                    ad.position_m[1] * inv_scale - bp_raw.y,
                    ad.position_m[2] * inv_scale - bp_raw.z,
                ),
                text_height: ad.height_m * inv_scale,
                flags,
                ..Default::default()
            };
            let mut ent = Entity::new(EntityType::AttributeDefinition(attdef));
            ent.common = make_common(ad.layer.as_deref().unwrap_or("0"), None);
            ent.common.handle = dxf::Handle(next_block_ent_h);
            next_block_ent_h = next_block_ent_h.saturating_add(1);
            blk_entities.push(ent);
            defaults_for_insert.insert(ad.tag.clone(), ad.default_value.clone());
        }
    }

    drawing.add_block(Block {
        name: block_name.to_string(),
        base_point: bp_raw.clone(),
        entities: blk_entities,
        ..Default::default()
    });
    modified.push(format!("BLOCK:{block_name}"));

    if matches!(source_entity_disposition, "delete" | "replace_with_insert")
        && !source_norm_handles.is_empty()
    {
        for nh in &source_norm_handles {
            let ent_pos = drawing
                .entities()
                .position(|e| format!("{:X}", e.common.handle.0) == *nh);
            if let Some(pos) = ent_pos {
                let _ = drawing.remove_entity(pos);
                erased.push(nh.clone());
            }
        }
        if source_entity_disposition == "replace_with_insert" {
            let mut ins = Insert {
                name: block_name.to_string(),
                location: bp_raw.clone(),
                x_scale_factor: 1.0,
                y_scale_factor: 1.0,
                z_scale_factor: 1.0,
                ..Default::default()
            };
            for (tag, val) in defaults_for_insert {
                ins.add_attribute(
                    drawing,
                    Attribute {
                        attribute_tag: tag,
                        value: val,
                        location: bp_raw.clone(),
                        text_height: 0.25 * inv_scale,
                        ..Default::default()
                    },
                );
            }
            let mut ent = Entity::new(EntityType::Insert(ins));
            ent.common = make_common("0", None);
            created.push(ensure_unique_handles_on_add(drawing, ent));
        }
    }
    Ok(())
}

fn shift_entity_raw(ent: &mut Entity, dx: f64, dy: f64, dz: f64) {
    let shift_pt = |p: &mut Point| {
        p.x += dx;
        p.y += dy;
        p.z += dz;
    };
    match &mut ent.specific {
        EntityType::Line(l) => {
            shift_pt(&mut l.p1);
            shift_pt(&mut l.p2);
        }
        EntityType::Circle(c) => shift_pt(&mut c.center),
        EntityType::Arc(a) => shift_pt(&mut a.center),
        EntityType::LwPolyline(pl) => {
            for v in &mut pl.vertices {
                v.x += dx;
                v.y += dy;
            }
        }
        EntityType::Text(t) => shift_pt(&mut t.location),
        EntityType::Insert(ins) => shift_pt(&mut ins.location),
        EntityType::ModelPoint(p) => shift_pt(&mut p.location),
        EntityType::AttributeDefinition(ad) => shift_pt(&mut ad.location),
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn exec_block_rename_or_replace(
    drawing: &mut Drawing,
    block_hatches: &mut BTreeMap<String, Vec<RawHatchEntity>>,
    block_unsupported: &mut BTreeMap<String, Vec<RawPreservedEntity>>,
    block_order: &mut BTreeMap<String, Vec<DxfOrderedEntityToken>>,
    sub_action: &str,
    old_block_name: &str,
    new_block_name: &str,
    target_insert_handles: Option<&[String]>,
    purge_old_block_if_unreferenced: bool,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    match sub_action {
        "rename_definition" => {
            if drawing
                .blocks()
                .any(|b| b.name.eq_ignore_ascii_case(new_block_name))
            {
                return Err(DxfError::MutationError(format!(
                    "Target block '{new_block_name}' already exists"
                )));
            }
            let blk = drawing
                .blocks_mut()
                .find(|b| b.name.eq_ignore_ascii_case(old_block_name))
                .ok_or_else(|| {
                    DxfError::MutationError(format!("Block '{old_block_name}' not found"))
                })?;
            let actual_old = blk.name.clone();
            blk.name = new_block_name.to_string();

            if let Some(v) = block_hatches.remove(&actual_old) {
                block_hatches.insert(new_block_name.to_string(), v);
            }
            if let Some(v) = block_unsupported.remove(&actual_old) {
                block_unsupported.insert(new_block_name.to_string(), v);
            }
            if let Some(v) = block_order.remove(&actual_old) {
                block_order.insert(new_block_name.to_string(), v);
            }

            for e in drawing.entities_mut() {
                if let EntityType::Insert(ref mut ins) = e.specific {
                    if ins.name.eq_ignore_ascii_case(&actual_old) {
                        ins.name = new_block_name.to_string();
                    }
                }
            }
            for b in drawing.blocks_mut() {
                for e in &mut b.entities {
                    if let EntityType::Insert(ref mut ins) = e.specific {
                        if ins.name.eq_ignore_ascii_case(&actual_old) {
                            ins.name = new_block_name.to_string();
                        }
                    }
                }
            }
            modified.push(format!("BLOCK:{new_block_name}"));
        }
        "replace_references" => {
            let canonical_new = drawing
                .blocks()
                .find(|b| b.name.eq_ignore_ascii_case(new_block_name))
                .map(|b| b.name.clone())
                .ok_or_else(|| {
                    DxfError::MutationError(format!(
                        "Replacement block '{new_block_name}' not found"
                    ))
                })?;
            let filter: Option<BTreeSet<String>> =
                target_insert_handles.map(|hs| hs.iter().map(|h| normalize_handle(h)).collect());
            for e in drawing.entities_mut() {
                let h = format!("{:X}", e.common.handle.0);
                if filter.as_ref().is_some_and(|f| !f.contains(&h)) {
                    continue;
                }
                if let EntityType::Insert(ref mut ins) = e.specific {
                    if ins.name.eq_ignore_ascii_case(old_block_name) {
                        ins.name = canonical_new.clone();
                        modified.push(h);
                    }
                }
            }
            if purge_old_block_if_unreferenced {
                let still_used = drawing.entities().any(|e| {
                    matches!(&e.specific, EntityType::Insert(ins) if ins.name.eq_ignore_ascii_case(old_block_name))
                });
                if !still_used {
                    let rem_idx = drawing
                        .blocks()
                        .position(|b| b.name.eq_ignore_ascii_case(old_block_name));
                    if let Some(idx) = rem_idx {
                        if let Some(rem) = drawing.remove_block(idx) {
                            block_hatches.remove(&rem.name);
                            block_unsupported.remove(&rem.name);
                            block_order.remove(&rem.name);
                        }
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_block_attribute_edit_or_sync(
    drawing: &mut Drawing,
    inv_scale: f64,
    updates: Option<&[DxfBlockAttributeUpdate]>,
    attsync_block_names: Option<&[String]>,
    fail_on_missing_tag: bool,
    created: &mut Vec<String>,
    modified: &mut Vec<String>,
    erased: &mut Vec<String>,
) -> Result<(), DxfError> {
    if let Some(ups) = updates {
        for upd in ups {
            let nh = normalize_handle(&upd.handle);
            let ent = drawing
                .entities_mut()
                .find(|e| format!("{:X}", e.common.handle.0) == nh)
                .ok_or_else(|| {
                    DxfError::MutationError(format!(
                        "BlockReference handle '{}' not found",
                        upd.handle
                    ))
                })?;
            let EntityType::Insert(ref mut ins) = ent.specific else {
                return Err(DxfError::MutationError(format!(
                    "Handle '{}' is not an INSERT block reference",
                    upd.handle
                )));
            };
            for (tag, val) in &upd.attributes {
                if let Some(att) = ins
                    .attributes_mut()
                    .find(|a| a.attribute_tag.eq_ignore_ascii_case(tag))
                {
                    att.value = val.clone();
                } else if fail_on_missing_tag {
                    return Err(DxfError::MutationError(format!(
                        "Attribute tag '{tag}' missing on INSERT '{}'",
                        upd.handle
                    )));
                }
            }
            modified.push(nh);
        }
    }

    if let Some(bnames) = attsync_block_names {
        let block_attdefs: BTreeMap<String, Vec<AttributeDefinition>> = drawing
            .blocks()
            .filter(|b| bnames.iter().any(|n| n.eq_ignore_ascii_case(&b.name)))
            .map(|b| {
                let ads = b
                    .entities
                    .iter()
                    .filter_map(|e| match &e.specific {
                        EntityType::AttributeDefinition(ad) => Some(ad.clone()),
                        _ => None,
                    })
                    .collect();
                (b.name.to_ascii_uppercase(), ads)
            })
            .collect();

        let indices_to_sync: Vec<usize> = drawing
            .entities()
            .enumerate()
            .filter_map(|(i, e)| match &e.specific {
                EntityType::Insert(ins)
                    if block_attdefs.contains_key(&ins.name.to_ascii_uppercase()) =>
                {
                    Some(i)
                }
                _ => None,
            })
            .collect();

        for idx in indices_to_sync.into_iter().rev() {
            let Some(orig_ent) = drawing.remove_entity(idx) else {
                continue;
            };
            let old_h = format!("{:X}", orig_ent.common.handle.0);
            let EntityType::Insert(orig_ins) = orig_ent.specific else {
                continue;
            };
            let Some(ads) = block_attdefs.get(&orig_ins.name.to_ascii_uppercase()) else {
                continue;
            };
            let existing_vals: BTreeMap<String, String> = orig_ins
                .attributes()
                .map(|a| (a.attribute_tag.to_ascii_uppercase(), a.value.clone()))
                .collect();
            let mut synced = Insert {
                name: orig_ins.name.clone(),
                location: orig_ins.location.clone(),
                x_scale_factor: orig_ins.x_scale_factor,
                y_scale_factor: orig_ins.y_scale_factor,
                z_scale_factor: orig_ins.z_scale_factor,
                rotation: orig_ins.rotation,
                ..Default::default()
            };
            for ad in ads {
                let preserved = existing_vals
                    .get(&ad.text_tag.to_ascii_uppercase())
                    .cloned()
                    .unwrap_or_else(|| ad.value.clone());
                synced.add_attribute(
                    drawing,
                    Attribute {
                        attribute_tag: ad.text_tag.clone(),
                        value: preserved,
                        location: Point::new(
                            orig_ins.location.x + ad.location.x,
                            orig_ins.location.y + ad.location.y,
                            orig_ins.location.z + ad.location.z,
                        ),
                        text_height: if ad.text_height > 0.0 {
                            ad.text_height
                        } else {
                            0.25 * inv_scale
                        },
                        ..Default::default()
                    },
                );
            }
            let mut replacement = Entity::new(EntityType::Insert(synced));
            replacement.common = orig_ent.common;
            replacement.common.handle = dxf::Handle(0);
            let new_h = ensure_unique_handles_on_add(drawing, replacement);
            erased.push(old_h);
            created.push(new_h);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_wblock_export(
    drawing: &Drawing,
    workspace: Option<&Path>,
    inv_scale: f64,
    block_name: Option<&str>,
    source_handles: Option<&[String]>,
    base_point_m: Option<[f64; 3]>,
    target_file_path: &str,
    overwrite: bool,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let dest = if let Some(ws) = workspace {
        resolve_safe_workspace_path(ws, target_file_path)
            .map_err(|e| DxfError::MutationError(format!("Workspace path check failed: {e}")))?
    } else {
        let p = Path::new(target_file_path);
        if p.is_absolute()
            || p.components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(DxfError::MutationError(
                "WblockExport target_file_path must be a clean relative workspace path".into(),
            ));
        }
        p.to_path_buf()
    };
    if dest.exists() && !overwrite {
        return Err(DxfError::MutationError(format!(
            "WblockExport target '{}' already exists and overwrite=false",
            dest.display()
        )));
    }

    let mut out_doc = Drawing::new();
    out_doc.header.version = AcadVersion::R2000;
    out_doc.header.default_drawing_units = drawing.header.default_drawing_units;
    for l in drawing.layers() {
        if !out_doc
            .layers()
            .any(|el| el.name.eq_ignore_ascii_case(&l.name))
        {
            out_doc.add_layer(l.clone());
        }
    }

    let bp = base_point_m.unwrap_or([0.0, 0.0, 0.0]);
    let bp_raw = pt_raw(&bp, inv_scale);
    if let Some(bn) = block_name {
        let blk = drawing
            .blocks()
            .find(|b| b.name.eq_ignore_ascii_case(bn))
            .ok_or_else(|| DxfError::MutationError(format!("Block '{bn}' not found")))?;
        for e in &blk.entities {
            let mut cloned = e.clone();
            cloned.common.handle = dxf::Handle(0);
            shift_entity_raw(
                &mut cloned,
                -blk.base_point.x - bp_raw.x,
                -blk.base_point.y - bp_raw.y,
                -blk.base_point.z - bp_raw.z,
            );
            let _ = ensure_unique_handles_on_add(&mut out_doc, cloned);
        }
    } else if let Some(hs) = source_handles {
        for h in hs {
            let nh = normalize_handle(h);
            let ent = drawing
                .entities()
                .find(|e| format!("{:X}", e.common.handle.0) == nh)
                .ok_or_else(|| DxfError::MutationError(format!("Source handle '{h}' not found")))?;
            let mut cloned = ent.clone();
            cloned.common.handle = dxf::Handle(0);
            shift_entity_raw(&mut cloned, -bp_raw.x, -bp_raw.y, -bp_raw.z);
            let _ = ensure_unique_handles_on_add(&mut out_doc, cloned);
        }
    }

    let mut bytes = Vec::new();
    out_doc.save(&mut bytes)?;
    write_file_atomically(&dest, &bytes).map_err(|e| {
        DxfError::ExportError(format!(
            "Failed writing Wblock DXF '{}': {e}",
            dest.display()
        ))
    })?;
    let _ = load_dxf_document(&dest)?;
    modified.push(format!("WBLOCK:{target_file_path}"));
    Ok(())
}

fn allocate_next_raw_handle(
    drawing: &mut Drawing,
    raw_hatches: &[RawHatchEntity],
    raw_unsupported: &[RawPreservedEntity],
) -> String {
    let mut max_h = drawing.header.next_available_handle.0.max(0x1000);
    for e in drawing.entities() {
        max_h = max_h.max(e.common.handle.0.saturating_add(1));
    }
    for h in raw_hatches {
        if let Some(ref s) = h.handle {
            if let Ok(v) = u64::from_str_radix(s.trim(), 16) {
                max_h = max_h.max(v.saturating_add(1));
            }
        }
    }
    for u in raw_unsupported {
        if let Some(ref s) = u.handle {
            if let Ok(v) = u64::from_str_radix(s.trim(), 16) {
                max_h = max_h.max(v.saturating_add(1));
            }
        }
    }
    drawing.header.next_available_handle = dxf::Handle(max_h.saturating_add(1));
    format!("{:X}", max_h)
}

#[allow(clippy::too_many_arguments)]
fn exec_modify_where(
    drawing: &mut Drawing,
    raw_hatches: &mut Vec<RawHatchEntity>,
    raw_unsupported: &mut Vec<RawPreservedEntity>,
    layer_flags: &BTreeMap<String, crate::raw_scan::RawLayerMeta>,
    scale: f64,
    where_filter: &DxfSelectionFilter,
    expected_match_count: Option<usize>,
    expected_resolved_handles_sha256: Option<&str>,
    set_action: &DxfModifyWhereAction,
    modified: &mut Vec<String>,
    erased: &mut Vec<String>,
) -> Result<(), DxfError> {
    let mode = where_filter
        .mode
        .as_deref()
        .unwrap_or("by_visual_properties");
    let (matched, _, _, _) =
        evaluate_selection_filter_on_drawing(drawing, layer_flags, scale, mode, where_filter)?;
    let handles: Vec<String> = matched.into_iter().map(|(h, _, _, _)| h).collect();
    if let Some(exp_c) = expected_match_count {
        if handles.len() != exp_c {
            return Err(DxfError::MutationError(format!(
                "STALE_DRAWING_CONTEXT: ModifyWhere expected_match_count={exp_c}, actual={}",
                handles.len()
            )));
        }
    }
    if let Some(exp_sha) = expected_resolved_handles_sha256 {
        let act_sha = selection_handles_sha256(&handles);
        if !act_sha.eq_ignore_ascii_case(exp_sha) {
            return Err(DxfError::MutationError(
                "STALE_DRAWING_CONTEXT: ModifyWhere resolved handle digest mismatch".into(),
            ));
        }
    }
    let target_set: BTreeSet<String> = handles.iter().cloned().collect();
    if set_action.erase.unwrap_or(false) {
        ensure_erase_safe_with_raw_order(raw_hatches, raw_unsupported)?;
        let _ = remove_entities_by_handle_set(drawing, raw_hatches, raw_unsupported, &target_set)?;
        erased.extend(target_set);
        return Ok(());
    }
    for ent in drawing.entities_mut() {
        let h = format!("{:X}", ent.common.handle.0);
        if !target_set.contains(&h) {
            continue;
        }
        if let Some(ref tl) = set_action.target_layer {
            ent.common.layer = tl.clone();
        }
        if set_action.reset_bylayer.unwrap_or(false) {
            ent.common.color = Color::by_layer();
            ent.common.line_type_name = "BYLAYER".to_string();
            ent.common.lineweight_enum_value = -1;
        }
        if let Some(c) = set_action.color_index {
            ent.common.color = Color::from_index(c.clamp(1, 255) as u8);
        }
        if let Some(ref lt) = set_action.linetype {
            ent.common.line_type_name = lt.clone();
        }
        if let Some(lw) = set_action.lineweight {
            ent.common.lineweight_enum_value = lw;
        }
        modified.push(h);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_create_wipeout(
    drawing: &mut Drawing,
    raw_hatches: &[RawHatchEntity],
    raw_unsupported: &mut Vec<RawPreservedEntity>,
    inv_scale: f64,
    vertices_m: &[[f64; 2]],
    show_frame: bool,
    layer: &str,
    created: &mut Vec<String>,
) {
    ensure_dxf_min_r14(drawing);
    let handle = allocate_next_raw_handle(drawing, raw_hatches, raw_unsupported);
    let min_x = vertices_m
        .iter()
        .map(|v| v[0])
        .fold(f64::INFINITY, f64::min);
    let min_y = vertices_m
        .iter()
        .map(|v| v[1])
        .fold(f64::INFINITY, f64::min);
    let max_x = vertices_m
        .iter()
        .map(|v| v[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let max_y = vertices_m
        .iter()
        .map(|v| v[1])
        .fold(f64::NEG_INFINITY, f64::max);
    let w = (max_x - min_x).max(1e-6);
    let h = (max_y - min_y).max(1e-6);
    let cx = 0.5 * (min_x + max_x);
    let cy = 0.5 * (min_y + max_y);

    let mut pairs = vec![
        DxfRawCodePair {
            code: 5,
            value: handle.clone(),
        },
        DxfRawCodePair {
            code: 100,
            value: "AcDbEntity".to_string(),
        },
        DxfRawCodePair {
            code: 8,
            value: layer.to_string(),
        },
        DxfRawCodePair {
            code: 100,
            value: "AcDbWipeout".to_string(),
        },
        DxfRawCodePair {
            code: 90,
            value: "0".to_string(),
        },
        DxfRawCodePair {
            code: 10,
            value: format!("{}", min_x * inv_scale),
        },
        DxfRawCodePair {
            code: 20,
            value: format!("{}", min_y * inv_scale),
        },
        DxfRawCodePair {
            code: 30,
            value: "0.0".to_string(),
        },
        DxfRawCodePair {
            code: 11,
            value: format!("{}", w * inv_scale),
        },
        DxfRawCodePair {
            code: 21,
            value: "0.0".to_string(),
        },
        DxfRawCodePair {
            code: 31,
            value: "0.0".to_string(),
        },
        DxfRawCodePair {
            code: 12,
            value: "0.0".to_string(),
        },
        DxfRawCodePair {
            code: 22,
            value: format!("{}", h * inv_scale),
        },
        DxfRawCodePair {
            code: 32,
            value: "0.0".to_string(),
        },
        DxfRawCodePair {
            code: 13,
            value: "1.0".to_string(),
        },
        DxfRawCodePair {
            code: 23,
            value: "1.0".to_string(),
        },
        DxfRawCodePair {
            code: 70,
            value: if show_frame { "7" } else { "3" }.to_string(),
        },
        DxfRawCodePair {
            code: 280,
            value: "1".to_string(),
        },
        DxfRawCodePair {
            code: 281,
            value: "50".to_string(),
        },
        DxfRawCodePair {
            code: 282,
            value: "50".to_string(),
        },
        DxfRawCodePair {
            code: 283,
            value: "0".to_string(),
        },
        DxfRawCodePair {
            code: 71,
            value: "2".to_string(),
        },
        DxfRawCodePair {
            code: 91,
            value: (vertices_m.len() + 1).to_string(),
        },
    ];
    for v in vertices_m.iter().chain(std::iter::once(&vertices_m[0])) {
        pairs.push(DxfRawCodePair {
            code: 14,
            value: format!("{}", (v[0] - cx) / w),
        });
        pairs.push(DxfRawCodePair {
            code: 24,
            value: format!("{}", -(v[1] - cy) / h),
        });
    }
    raw_unsupported.push(RawPreservedEntity {
        entity_type: "WIPEOUT".to_string(),
        handle: Some(handle.clone()),
        layer: layer.to_string(),
        owner_handle: None,
        in_block_name: None,
        sequence_index: usize::MAX,
        prev_entity_handle: None,
        next_entity_handle: None,
        raw_pairs: pairs,
    });
    created.push(handle);
}

#[allow(clippy::too_many_arguments)]
fn exec_create_revision_cloud(
    drawing: &mut Drawing,
    inv_scale: f64,
    boundary_vertices_m: &[[f64; 2]],
    arc_chord_length_m: f64,
    revision_tag_text: Option<&str>,
    tag_position_m: Option<[f64; 3]>,
    layer: &str,
    color_index: Option<i16>,
    created: &mut Vec<String>,
) -> Result<(), DxfError> {
    let pts: Vec<Pt2> = boundary_vertices_m
        .iter()
        .map(|p| Pt2::new(p[0], p[1]))
        .collect::<Result<_, _>>()
        .map_err(|e| DxfError::MutationError(e.to_string()))?;
    let verts = generate_revision_cloud_vertices_2d(&pts, arc_chord_length_m)
        .map_err(|e| DxfError::MutationError(e.to_string()))?;
    let mut poly = LwPolyline::default();
    poly.set_is_closed(true);
    for v in verts {
        poly.vertices.push(LwPolylineVertex {
            x: v.x * inv_scale,
            y: v.y * inv_scale,
            bulge: v.bulge,
            ..Default::default()
        });
    }
    let mut ent = Entity::new(EntityType::LwPolyline(poly));
    ent.common = make_common(layer, color_index);
    created.push(ensure_unique_handles_on_add(drawing, ent));

    if let Some(tag) = revision_tag_text.filter(|t| !t.trim().is_empty()) {
        let max_x = boundary_vertices_m
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max);
        let max_y = boundary_vertices_m
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max);
        let tp = tag_position_m.unwrap_or([max_x + 0.5 * arc_chord_length_m, max_y, 0.0]);
        let r = arc_chord_length_m.max(0.25);
        let mut tri = LwPolyline::default();
        tri.set_is_closed(true);
        for k in 0..3 {
            let ang = std::f64::consts::FRAC_PI_2 + (k as f64) * 2.0 * std::f64::consts::PI / 3.0;
            tri.vertices.push(LwPolylineVertex {
                x: (tp[0] + r * ang.cos()) * inv_scale,
                y: (tp[1] + r * ang.sin()) * inv_scale,
                bulge: 0.0,
                ..Default::default()
            });
        }
        let mut tri_ent = Entity::new(EntityType::LwPolyline(tri));
        tri_ent.common = make_common(layer, color_index);
        created.push(ensure_unique_handles_on_add(drawing, tri_ent));

        let txt = Text {
            value: tag.trim().to_string(),
            location: pt_raw(&[tp[0] - 0.35 * r, tp[1] - 0.25 * r, tp[2]], inv_scale),
            text_height: 0.55 * r * inv_scale,
            ..Default::default()
        };
        let mut txt_ent = Entity::new(EntityType::Text(txt));
        txt_ent.common = make_common(layer, color_index);
        created.push(ensure_unique_handles_on_add(drawing, txt_ent));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_text_replace_and_normalize(
    drawing: &mut Drawing,
    raw_unsupported: &mut [RawPreservedEntity],
    find_pattern: Option<&str>,
    replace_with: &str,
    is_regex: bool,
    case_sensitive: bool,
    strip_mtext_fmt: bool,
    trim_ws: bool,
    allow_dim_prefix_suffix: bool,
    handles: Option<&[String]>,
    layer_filter: Option<&[String]>,
    scopes: Option<&[String]>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let target_set = handles.map(normalize_handle_set);
    let layer_set: Option<BTreeSet<String>> =
        layer_filter.map(|ls| ls.iter().map(|s| s.trim().to_ascii_uppercase()).collect());
    let scope_set: BTreeSet<String> = scopes
        .map(|sc| sc.iter().map(|s| s.to_ascii_lowercase()).collect())
        .unwrap_or_default();
    let want_scope = |k: &str| scope_set.is_empty() || scope_set.contains(k);

    let transform_str = |s: &str, is_mtext: bool| -> Result<(String, bool), DxfError> {
        let mut cur = if strip_mtext_fmt && is_mtext {
            strip_mtext_formatting(s)
        } else {
            s.to_string()
        };
        if let Some(pat) = find_pattern.filter(|p| !p.is_empty()) {
            let (next, _) =
                replace_text_pattern(&cur, pat, replace_with, is_regex, case_sensitive, false)?;
            cur = next;
        }
        if trim_ws {
            cur = cur.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        Ok((cur.clone(), cur != s))
    };

    for ent in drawing.entities_mut() {
        let h = format!("{:X}", ent.common.handle.0);
        if let Some(ref ts) = target_set {
            if !ts.contains(&h) {
                continue;
            }
        }
        if let Some(ref ls) = layer_set {
            if !ls.contains(&ent.common.layer.to_ascii_uppercase()) {
                continue;
            }
        }
        match &mut ent.specific {
            EntityType::Text(t) if want_scope("text") => {
                let (next, changed) = transform_str(&t.value, false)?;
                if changed {
                    t.value = next;
                    modified.push(h);
                }
            }
            EntityType::MText(m) if want_scope("mtext") => {
                let mut combined = m.extended_text.join("");
                combined.push_str(&m.text);
                let (next, changed) = transform_str(&combined, true)?;
                if changed {
                    m.extended_text.clear();
                    m.text = next;
                    modified.push(h);
                }
            }
            EntityType::Insert(ins) if want_scope("attributes") => {
                let mut any_att = false;
                for att in ins.attributes_mut() {
                    let (next, changed) = transform_str(&att.value, false)?;
                    if changed {
                        att.value = next;
                        any_att = true;
                    }
                }
                if any_att {
                    modified.push(h);
                }
            }
            EntityType::RotatedDimension(d)
                if scope_set.contains("dimensions")
                    || target_set.as_ref().is_some_and(|ts| ts.contains(&h)) =>
            {
                if !allow_dim_prefix_suffix {
                    return Err(DxfError::MutationError(format!(
                        "REFUSED_DIMENSION_MEASUREMENT_FORGE: text_replace_and_normalize cannot alter DIMENSION '{h}' unless allow_dimension_prefix_suffix=true"
                    )));
                }
                let (next, changed) = transform_str(&d.dimension_base.text, false)?;
                if !next.contains("<>") {
                    return Err(DxfError::MutationError(format!(
                        "REFUSED_DIMENSION_MEASUREMENT_FORGE: resulting dimension text '{next}' on '{h}' must preserve '<>' measurement placeholder"
                    )));
                }
                if changed {
                    d.dimension_base.text = next;
                    modified.push(h);
                }
            }
            _ => {}
        }
    }
    if want_scope("mleaders") {
        for u in raw_unsupported.iter_mut() {
            if !u.entity_type.eq_ignore_ascii_case("MULTILEADER") {
                continue;
            }
            let Some(ref h) = u.handle else { continue };
            let nh = normalize_handle(h);
            if target_set.as_ref().is_some_and(|ts| !ts.contains(&nh)) {
                continue;
            }
            if layer_set
                .as_ref()
                .is_some_and(|ls| !ls.contains(&u.layer.to_ascii_uppercase()))
            {
                continue;
            }
            let mut any_chg = false;
            for p in &mut u.raw_pairs {
                if p.code == 304 {
                    let (next, changed) = transform_str(&p.value, true)?;
                    if changed {
                        p.value = next;
                        any_chg = true;
                    }
                }
            }
            if any_chg {
                modified.push(nh);
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_text_edit_and_mask(
    drawing: &mut Drawing,
    inv_scale: f64,
    handles: &[String],
    text_value: Option<&str>,
    text_height_m: Option<f64>,
    rotation_deg: Option<f64>,
    text_style: Option<&str>,
    width_m: Option<f64>,
    justification_or_attachment: Option<&str>,
    background_mask_enabled: Option<bool>,
    background_scale_factor: Option<f64>,
    background_aci_color: Option<i16>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let target_set = normalize_handle_set(handles);
    let mut matched = 0usize;
    for ent in drawing.entities_mut() {
        let h = format!("{:X}", ent.common.handle.0);
        if !target_set.contains(&h) {
            continue;
        }
        matched += 1;
        match &mut ent.specific {
            EntityType::Text(t) => {
                if let Some(v) = text_value {
                    t.value = v.to_string();
                }
                if let Some(th) = text_height_m {
                    t.text_height = th * inv_scale;
                }
                if let Some(rot) = rotation_deg {
                    t.rotation = rot;
                }
                if let Some(st) = text_style {
                    t.text_style_name = st.to_string();
                }
                if let Some(just) = justification_or_attachment {
                    let jl = just.to_ascii_lowercase();
                    if jl.contains("center") {
                        t.horizontal_text_justification = HorizontalTextJustification::Center;
                        t.second_alignment_point = t.location.clone();
                    } else if jl.contains("right") {
                        t.horizontal_text_justification = HorizontalTextJustification::Right;
                        t.second_alignment_point = t.location.clone();
                    } else if jl.contains("left") {
                        t.horizontal_text_justification = HorizontalTextJustification::Left;
                    }
                    if jl.contains("middle") {
                        t.vertical_text_justification = VerticalTextJustification::Middle;
                        t.second_alignment_point = t.location.clone();
                    } else if jl.contains("top") {
                        t.vertical_text_justification = VerticalTextJustification::Top;
                        t.second_alignment_point = t.location.clone();
                    }
                }
            }
            EntityType::MText(m) => {
                if let Some(v) = text_value {
                    m.extended_text.clear();
                    m.text = v.to_string();
                }
                if let Some(th) = text_height_m {
                    m.initial_text_height = th * inv_scale;
                }
                if let Some(rot) = rotation_deg {
                    m.rotation_angle = rot.to_radians();
                }
                if let Some(st) = text_style {
                    m.text_style_name = st.to_string();
                }
                if let Some(w) = width_m {
                    m.reference_rectangle_width = w * inv_scale;
                }
                if let Some(att) = justification_or_attachment {
                    m.attachment_point = match att.to_ascii_lowercase().as_str() {
                        "top_center" | "topcenter" => AttachmentPoint::TopCenter,
                        "top_right" | "topright" => AttachmentPoint::TopRight,
                        "middle_left" | "middleleft" => AttachmentPoint::MiddleLeft,
                        "middle_center" | "middlecenter" => AttachmentPoint::MiddleCenter,
                        "middle_right" | "middleright" => AttachmentPoint::MiddleRight,
                        "bottom_left" | "bottomleft" => AttachmentPoint::BottomLeft,
                        "bottom_center" | "bottomcenter" => AttachmentPoint::BottomCenter,
                        "bottom_right" | "bottomright" => AttachmentPoint::BottomRight,
                        _ => AttachmentPoint::TopLeft,
                    };
                }
                if let Some(enabled) = background_mask_enabled {
                    if enabled {
                        m.background_fill_setting = match background_aci_color {
                            Some(c) if (1..=255).contains(&c) => {
                                m.background_fill_color = Color::from_index(c as u8);
                                BackgroundFillSetting::UseBackgroundFillColor
                            }
                            _ => BackgroundFillSetting::UseDrawingWindowColor,
                        };
                        m.fill_box_scale = background_scale_factor.unwrap_or(1.15);
                    } else {
                        m.background_fill_setting = BackgroundFillSetting::Off;
                    }
                }
            }
            other => {
                return Err(DxfError::MutationError(format!(
                    "TextEditAndMask target '{h}' is {}, expected TEXT or MTEXT",
                    dxf_specific_type_name(other)
                )));
            }
        }
        modified.push(h);
    }
    if matched != target_set.len() {
        return Err(DxfError::MutationError(format!(
            "TextEditAndMask expected {} handle(s), found {matched}",
            target_set.len()
        )));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_create_dimension_extended(
    drawing: &mut Drawing,
    inv_scale: f64,
    subtype: &str,
    vertex_or_origin_m: Option<[f64; 3]>,
    point_1_m: [f64; 3],
    point_2_m: Option<[f64; 3]>,
    line_2_start_m: Option<[f64; 3]>,
    line_2_end_m: Option<[f64; 3]>,
    arc_line_point_m: [f64; 3],
    dim_style: Option<&str>,
    layer: &str,
    color_index: Option<i16>,
    created: &mut Vec<String>,
) -> Result<(), DxfError> {
    let style_name = dim_style.unwrap_or("STANDARD").to_string();
    let specific = match subtype {
        "angular_3point" => {
            let v = vertex_or_origin_m.unwrap();
            let p2 = point_2_m.unwrap();
            let u1 = [point_1_m[0] - v[0], point_1_m[1] - v[1]];
            let u2 = [p2[0] - v[0], p2[1] - v[1]];
            let n1 = (u1[0] * u1[0] + u1[1] * u1[1]).sqrt();
            let n2 = (u2[0] * u2[0] + u2[1] * u2[1]).sqrt();
            if n1 <= 1e-9 || n2 <= 1e-9 {
                return Err(DxfError::MutationError(
                    "angular_3point rays cannot have zero length".into(),
                ));
            }
            let cos_t = ((u1[0] * u2[0] + u1[1] * u2[1]) / (n1 * n2)).clamp(-1.0, 1.0);
            let angle_rad = cos_t.acos();
            let base = DimensionBase {
                definition_point_1: pt_raw(&v, inv_scale),
                text_mid_point: pt_raw(&arc_line_point_m, inv_scale),
                dimension_type: DimensionType::AngularThreePoint,
                actual_measurement: angle_rad,
                text: "<>".to_string(),
                dimension_style_name: style_name,
                is_at_user_defined_location: true,
                ..Default::default()
            };
            EntityType::AngularThreePointDimension(AngularThreePointDimension {
                dimension_base: base,
                definition_point_2: pt_raw(&point_1_m, inv_scale),
                definition_point_3: pt_raw(&p2, inv_scale),
                definition_point_4: pt_raw(&v, inv_scale),
                definition_point_5: pt_raw(&arc_line_point_m, inv_scale),
            })
        }
        "angular_2line" => {
            let l1s = point_1_m;
            let l1e = point_2_m.unwrap();
            let l2s = line_2_start_m.unwrap();
            let l2e = line_2_end_m.unwrap();
            let d1 = [l1e[0] - l1s[0], l1e[1] - l1s[1]];
            let d2 = [l2e[0] - l2s[0], l2e[1] - l2s[1]];
            let det = d1[0] * d2[1] - d1[1] * d2[0];
            if det.abs() <= 1e-9 {
                return Err(DxfError::MutationError(
                    "angular_2line lines are parallel".into(),
                ));
            }
            let t = ((l2s[0] - l1s[0]) * d2[1] - (l2s[1] - l1s[1]) * d2[0]) / det;
            let vtx = [l1s[0] + t * d1[0], l1s[1] + t * d1[1], 0.0];
            let n1 = (d1[0] * d1[0] + d1[1] * d1[1]).sqrt();
            let n2 = (d2[0] * d2[0] + d2[1] * d2[1]).sqrt();
            let cos_t = ((d1[0] * d2[0] + d1[1] * d2[1]) / (n1 * n2)).clamp(-1.0, 1.0);
            let angle_rad = cos_t.acos();
            let base = DimensionBase {
                definition_point_1: pt_raw(&vtx, inv_scale),
                text_mid_point: pt_raw(&arc_line_point_m, inv_scale),
                dimension_type: DimensionType::AngularThreePoint,
                actual_measurement: angle_rad,
                text: "<>".to_string(),
                dimension_style_name: style_name,
                is_at_user_defined_location: true,
                ..Default::default()
            };
            EntityType::AngularThreePointDimension(AngularThreePointDimension {
                dimension_base: base,
                definition_point_2: pt_raw(&l1e, inv_scale),
                definition_point_3: pt_raw(&l2e, inv_scale),
                definition_point_4: pt_raw(&vtx, inv_scale),
                definition_point_5: pt_raw(&arc_line_point_m, inv_scale),
            })
        }
        "ordinate_x" | "ordinate_y" => {
            let org = vertex_or_origin_m.unwrap_or([0.0, 0.0, 0.0]);
            let is_x = subtype == "ordinate_x";
            let meas_m = if is_x {
                (point_1_m[0] - org[0]).abs()
            } else {
                (point_1_m[1] - org[1]).abs()
            };
            let base = DimensionBase {
                definition_point_1: pt_raw(&org, inv_scale),
                text_mid_point: pt_raw(&arc_line_point_m, inv_scale),
                dimension_type: DimensionType::Ordinate,
                actual_measurement: meas_m * inv_scale,
                text: "<>".to_string(),
                dimension_style_name: style_name,
                is_ordinate_x_type: is_x,
                is_at_user_defined_location: true,
                ..Default::default()
            };
            EntityType::OrdinateDimension(OrdinateDimension {
                dimension_base: base,
                definition_point_2: pt_raw(&point_1_m, inv_scale),
                definition_point_3: pt_raw(&arc_line_point_m, inv_scale),
            })
        }
        other => {
            return Err(DxfError::MutationError(format!(
                "CreateDimensionExtended subtype '{other}' unsupported in headless DXF"
            )));
        }
    };
    let mut ent = Entity::new(specific);
    ent.common = make_common(layer, color_index);
    created.push(ensure_unique_handles_on_add(drawing, ent));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_create_dimension_chain_or_baseline(
    drawing: &mut Drawing,
    scale: f64,
    inv_scale: f64,
    mode: &str,
    points_m: Option<&[[f64; 3]]>,
    target_polyline_handle: Option<&str>,
    offset_dir_angle_deg: f64,
    first_line_offset_m: f64,
    stack_spacing_m: f64,
    dim_style: Option<&str>,
    layer: &str,
    color_index: Option<i16>,
    created: &mut Vec<String>,
) -> Result<(), DxfError> {
    let style_name = dim_style.unwrap_or("STANDARD").to_string();
    let pts: Vec<[f64; 3]> = if let Some(ps) = points_m {
        ps.to_vec()
    } else if let Some(ph) = target_polyline_handle {
        let nh = normalize_handle(ph);
        let ent = drawing
            .entities()
            .find(|e| format!("{:X}", e.common.handle.0) == nh)
            .ok_or_else(|| {
                DxfError::MutationError(format!("target_polyline_handle '{ph}' not found"))
            })?;
        let cad = convert_dxf_entity(ent, scale, &GeometricTolerance::default())?;
        match cad.kind {
            DxfCadEntityKind::LwPolyline { vertices, .. } => {
                vertices.into_iter().map(|v| [v.x_m, v.y_m, 0.0]).collect()
            }
            _ => {
                return Err(DxfError::MutationError(format!(
                    "target_polyline_handle '{ph}' is not an LWPOLYLINE"
                )));
            }
        }
    } else {
        return Err(DxfError::MutationError(
            "CreateDimensionChainOrBaseline requires points_m or target_polyline_handle".into(),
        ));
    };

    let rad = offset_dir_angle_deg.to_radians();
    let (s, c) = rad.sin_cos();
    let axis = [c, s];
    let perp = [-s, c];

    let mut add_rot_dim = |a: [f64; 3], b: [f64; 3], line_offset: f64| -> f64 {
        let proj_a = a[0] * axis[0] + a[1] * axis[1];
        let proj_b = b[0] * axis[0] + b[1] * axis[1];
        let meas_m = (proj_b - proj_a).abs();
        let mid_pt = [
            0.5 * (a[0] + b[0]) + perp[0] * line_offset,
            0.5 * (a[1] + b[1]) + perp[1] * line_offset,
            0.5 * (a[2] + b[2]),
        ];
        let base = DimensionBase {
            definition_point_1: pt_raw(&mid_pt, inv_scale),
            text_mid_point: pt_raw(&mid_pt, inv_scale),
            dimension_type: DimensionType::RotatedHorizontalOrVertical,
            actual_measurement: meas_m * inv_scale,
            text: "<>".to_string(),
            dimension_style_name: style_name.clone(),
            is_at_user_defined_location: true,
            ..Default::default()
        };
        let rot_dim = RotatedDimension {
            dimension_base: base,
            definition_point_2: pt_raw(&a, inv_scale),
            definition_point_3: pt_raw(&b, inv_scale),
            rotation_angle: offset_dir_angle_deg,
            ..Default::default()
        };
        let mut ent = Entity::new(EntityType::RotatedDimension(rot_dim));
        ent.common = make_common(layer, color_index);
        created.push(ensure_unique_handles_on_add(drawing, ent));
        meas_m
    };

    if mode == "baseline" {
        for (idx, p) in pts.iter().skip(1).enumerate() {
            let off = first_line_offset_m + (idx as f64) * stack_spacing_m;
            let _ = add_rot_dim(pts[0], *p, off);
        }
    } else if mode == "polyline_exterior_auto" && pts.len() >= 3 {
        let mut bay_sum = 0.0;
        let n = pts.len();
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            let seg = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            if seg <= 1e-6 {
                continue;
            }
            let base = DimensionBase {
                definition_point_1: pt_raw(&b, inv_scale),
                text_mid_point: pt_raw(
                    &[
                        0.5 * (a[0] + b[0]),
                        0.5 * (a[1] + b[1]) + first_line_offset_m,
                        0.0,
                    ],
                    inv_scale,
                ),
                dimension_type: DimensionType::Aligned,
                actual_measurement: seg * inv_scale,
                text: "<>".to_string(),
                dimension_style_name: style_name.clone(),
                is_at_user_defined_location: true,
                ..Default::default()
            };
            let rot = RotatedDimension {
                dimension_base: base,
                definition_point_2: pt_raw(&a, inv_scale),
                definition_point_3: pt_raw(&b, inv_scale),
                ..Default::default()
            };
            let mut ent = Entity::new(EntityType::RotatedDimension(rot));
            ent.common = make_common(layer, color_index);
            created.push(ensure_unique_handles_on_add(drawing, ent));
            bay_sum += seg;
        }
        let _ = bay_sum;
    } else {
        let mut bay_sum = 0.0;
        for w in pts.windows(2) {
            bay_sum += add_rot_dim(w[0], w[1], first_line_offset_m);
        }
        if mode == "chain_with_overall" && pts.len() >= 3 {
            let overall = add_rot_dim(
                pts[0],
                *pts.last().unwrap(),
                first_line_offset_m + stack_spacing_m,
            );
            let tol = (pts.len() as f64) * 1e-5;
            if (bay_sum - overall).abs() > tol {
                return Err(DxfError::MutationError(format!(
                    "chain_with_overall bay sum {bay_sum:.6} != overall {overall:.6} along angle {offset_dir_angle_deg}°"
                )));
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_create_leader_or_mleader(
    drawing: &mut Drawing,
    raw_hatches: &[RawHatchEntity],
    raw_unsupported: &mut Vec<RawPreservedEntity>,
    inv_scale: f64,
    sub_kind: &str,
    arrow_points_m: &[[f64; 3]],
    landing_point_m: [f64; 3],
    dogleg_length_m: f64,
    text_value: Option<&str>,
    text_height_m: f64,
    layer: &str,
    color_index: Option<i16>,
    created: &mut Vec<String>,
) {
    ensure_dxf_min_r14(drawing);
    let mut annot_handle = String::new();
    if sub_kind == "leader" {
        if let Some(tv) = text_value {
            let txt = Text {
                value: tv.to_string(),
                location: pt_raw(
                    &[
                        landing_point_m[0] + dogleg_length_m,
                        landing_point_m[1],
                        landing_point_m[2],
                    ],
                    inv_scale,
                ),
                text_height: text_height_m * inv_scale,
                ..Default::default()
            };
            let mut ent = Entity::new(EntityType::Text(txt));
            ent.common = make_common(layer, color_index);
            annot_handle = ensure_unique_handles_on_add(drawing, ent);
            created.push(annot_handle.clone());
        }
        let handle = allocate_next_raw_handle(drawing, raw_hatches, raw_unsupported);
        let arrow = arrow_points_m[0];
        let mut pairs = vec![
            DxfRawCodePair {
                code: 5,
                value: handle.clone(),
            },
            DxfRawCodePair {
                code: 100,
                value: "AcDbEntity".into(),
            },
            DxfRawCodePair {
                code: 8,
                value: layer.into(),
            },
            DxfRawCodePair {
                code: 100,
                value: "AcDbLeader".into(),
            },
            DxfRawCodePair {
                code: 3,
                value: "STANDARD".into(),
            },
            DxfRawCodePair {
                code: 71,
                value: "1".into(),
            },
            DxfRawCodePair {
                code: 72,
                value: "0".into(),
            },
            DxfRawCodePair {
                code: 73,
                value: "0".into(),
            },
            DxfRawCodePair {
                code: 76,
                value: "2".into(),
            },
            DxfRawCodePair {
                code: 10,
                value: format!("{}", arrow[0] * inv_scale),
            },
            DxfRawCodePair {
                code: 20,
                value: format!("{}", arrow[1] * inv_scale),
            },
            DxfRawCodePair {
                code: 30,
                value: format!("{}", arrow[2] * inv_scale),
            },
            DxfRawCodePair {
                code: 10,
                value: format!("{}", landing_point_m[0] * inv_scale),
            },
            DxfRawCodePair {
                code: 20,
                value: format!("{}", landing_point_m[1] * inv_scale),
            },
            DxfRawCodePair {
                code: 30,
                value: format!("{}", landing_point_m[2] * inv_scale),
            },
        ];
        if !annot_handle.is_empty() {
            pairs.push(DxfRawCodePair {
                code: 340,
                value: annot_handle,
            });
        }
        raw_unsupported.push(RawPreservedEntity {
            entity_type: "LEADER".into(),
            handle: Some(handle.clone()),
            layer: layer.into(),
            owner_handle: None,
            in_block_name: None,
            sequence_index: usize::MAX,
            prev_entity_handle: None,
            next_entity_handle: None,
            raw_pairs: pairs,
        });
        created.push(handle);
    } else {
        let handle = allocate_next_raw_handle(drawing, raw_hatches, raw_unsupported);
        let mut pairs = vec![
            DxfRawCodePair {
                code: 5,
                value: handle.clone(),
            },
            DxfRawCodePair {
                code: 100,
                value: "AcDbEntity".into(),
            },
            DxfRawCodePair {
                code: 8,
                value: layer.into(),
            },
            DxfRawCodePair {
                code: 100,
                value: "AcDbMLeader".into(),
            },
            DxfRawCodePair {
                code: 300,
                value: "CONTEXT_DATA{".into(),
            },
            DxfRawCodePair {
                code: 40,
                value: format!("{}", text_height_m * inv_scale),
            },
            DxfRawCodePair {
                code: 10,
                value: format!("{}", landing_point_m[0] * inv_scale),
            },
            DxfRawCodePair {
                code: 20,
                value: format!("{}", landing_point_m[1] * inv_scale),
            },
            DxfRawCodePair {
                code: 30,
                value: format!("{}", landing_point_m[2] * inv_scale),
            },
        ];
        if let Some(tv) = text_value {
            pairs.push(DxfRawCodePair {
                code: 304,
                value: tv.to_string(),
            });
        }
        for ap in arrow_points_m {
            pairs.push(DxfRawCodePair {
                code: 12,
                value: format!("{}", ap[0] * inv_scale),
            });
            pairs.push(DxfRawCodePair {
                code: 22,
                value: format!("{}", ap[1] * inv_scale),
            });
            pairs.push(DxfRawCodePair {
                code: 32,
                value: format!("{}", ap[2] * inv_scale),
            });
        }
        pairs.push(DxfRawCodePair {
            code: 301,
            value: "}".into(),
        });
        raw_unsupported.push(RawPreservedEntity {
            entity_type: "MULTILEADER".into(),
            handle: Some(handle.clone()),
            layer: layer.into(),
            owner_handle: None,
            in_block_name: None,
            sequence_index: usize::MAX,
            prev_entity_handle: None,
            next_entity_handle: None,
            raw_pairs: pairs,
        });
        created.push(handle);
    }
}

#[allow(clippy::too_many_arguments)]
fn exec_create_table_dxf(
    drawing: &mut Drawing,
    inv_scale: f64,
    insertion_point_m: [f64; 3],
    title: Option<&str>,
    headers: &[String],
    table_rows: &[Vec<String>],
    column_widths_m: &[f64],
    row_height_m: f64,
    text_height_m: f64,
    layer: &str,
    color_index: Option<i16>,
    created: &mut Vec<String>,
) {
    let mut all_rows: Vec<Vec<String>> = Vec::new();
    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        let mut t_row = vec![t.trim().to_string()];
        t_row.resize(headers.len(), String::new());
        all_rows.push(t_row);
    }
    all_rows.push(headers.to_vec());
    all_rows.extend(table_rows.iter().cloned());

    let x0 = insertion_point_m[0];
    let y0 = insertion_point_m[1];
    let z0 = insertion_point_m[2];
    let total_w: f64 = column_widths_m.iter().sum();
    let num_rows = all_rows.len();

    // Horizontal grid lines top-down
    for r in 0..=num_rows {
        let y = y0 - (r as f64) * row_height_m;
        let line = Line::new(
            pt_raw(&[x0, y, z0], inv_scale),
            pt_raw(&[x0 + total_w, y, z0], inv_scale),
        );
        let mut ent = Entity::new(EntityType::Line(line));
        ent.common = make_common(layer, color_index);
        created.push(ensure_unique_handles_on_add(drawing, ent));
    }
    // Vertical grid lines left-to-right
    let mut cur_x = x0;
    let bottom_y = y0 - (num_rows as f64) * row_height_m;
    for c in 0..=column_widths_m.len() {
        let line = Line::new(
            pt_raw(&[cur_x, y0, z0], inv_scale),
            pt_raw(&[cur_x, bottom_y, z0], inv_scale),
        );
        let mut ent = Entity::new(EntityType::Line(line));
        ent.common = make_common(layer, color_index);
        created.push(ensure_unique_handles_on_add(drawing, ent));
        if c < column_widths_m.len() {
            cur_x += column_widths_m[c];
        }
    }
    // Cell TEXT entities placed cleanly inside each cell rectangle
    for (r_idx, row) in all_rows.iter().enumerate() {
        let cell_y = y0 - (r_idx as f64 + 0.65) * row_height_m;
        let mut cx = x0;
        for (c_idx, val) in row.iter().enumerate() {
            if !val.trim().is_empty() {
                let txt = Text {
                    value: val.clone(),
                    location: pt_raw(&[cx + 0.1 * column_widths_m[c_idx], cell_y, z0], inv_scale),
                    text_height: text_height_m * inv_scale,
                    ..Default::default()
                };
                let mut ent = Entity::new(EntityType::Text(txt));
                ent.common = make_common(layer, color_index);
                created.push(ensure_unique_handles_on_add(drawing, ent));
            }
            cx += column_widths_m[c_idx];
        }
    }
}

enum HatchLoopSpec {
    Polyline(Vec<DxfVertex2D>),
    Circle {
        center_x: f64,
        center_y: f64,
        radius: f64,
    },
}

fn extract_closed_hatch_loop_from_handle(
    drawing: &Drawing,
    scale: f64,
    handle: &str,
) -> Result<HatchLoopSpec, DxfError> {
    let nh = normalize_handle(handle);
    let ent = drawing
        .entities()
        .find(|e| format!("{:X}", e.common.handle.0) == nh)
        .ok_or_else(|| DxfError::MutationError(format!("Boundary handle '{handle}' not found")))?;
    let cad = convert_dxf_entity(ent, scale, &GeometricTolerance::default())?;
    match cad.kind {
        DxfCadEntityKind::LwPolyline {
            vertices,
            is_closed,
            ..
        } if is_closed && vertices.len() >= 3 => Ok(HatchLoopSpec::Polyline(vertices)),
        DxfCadEntityKind::Circle {
            center, radius_m, ..
        } => Ok(HatchLoopSpec::Circle {
            center_x: center.x.value(),
            center_y: center.y.value(),
            radius: radius_m,
        }),
        _ => Err(DxfError::MutationError(format!(
            "Boundary handle '{handle}' must be a closed LWPOLYLINE (>=3 vertices) or CIRCLE for HATCH loop"
        ))),
    }
}

fn append_hatch_loop_pairs(
    pairs: &mut Vec<DxfRawCodePair>,
    loop_spec: &HatchLoopSpec,
    is_outer: bool,
    inv_scale: f64,
) {
    let flag_base = if is_outer { 1 } else { 16 };
    match loop_spec {
        HatchLoopSpec::Polyline(verts) => {
            let has_bulge = verts.iter().any(|v| v.bulge.abs() > 1e-9);
            pairs.push(DxfRawCodePair {
                code: 92,
                value: format!("{}", flag_base | 2),
            });
            pairs.push(DxfRawCodePair {
                code: 72,
                value: if has_bulge { "1" } else { "0" }.to_string(),
            });
            pairs.push(DxfRawCodePair {
                code: 73,
                value: "1".to_string(),
            });
            pairs.push(DxfRawCodePair {
                code: 93,
                value: verts.len().to_string(),
            });
            for v in verts {
                pairs.push(DxfRawCodePair {
                    code: 10,
                    value: format!("{}", v.x_m * inv_scale),
                });
                pairs.push(DxfRawCodePair {
                    code: 20,
                    value: format!("{}", v.y_m * inv_scale),
                });
                if has_bulge {
                    pairs.push(DxfRawCodePair {
                        code: 42,
                        value: format!("{}", v.bulge),
                    });
                }
            }
            pairs.push(DxfRawCodePair {
                code: 97,
                value: "0".to_string(),
            });
        }
        HatchLoopSpec::Circle {
            center_x,
            center_y,
            radius,
        } => {
            pairs.push(DxfRawCodePair {
                code: 92,
                value: format!("{flag_base}"),
            });
            pairs.push(DxfRawCodePair {
                code: 93,
                value: "1".to_string(),
            });
            pairs.push(DxfRawCodePair {
                code: 72,
                value: "2".to_string(),
            });
            pairs.push(DxfRawCodePair {
                code: 10,
                value: format!("{}", center_x * inv_scale),
            });
            pairs.push(DxfRawCodePair {
                code: 20,
                value: format!("{}", center_y * inv_scale),
            });
            pairs.push(DxfRawCodePair {
                code: 40,
                value: format!("{}", radius * inv_scale),
            });
            pairs.push(DxfRawCodePair {
                code: 50,
                value: "0.0".to_string(),
            });
            pairs.push(DxfRawCodePair {
                code: 51,
                value: "360.0".to_string(),
            });
            pairs.push(DxfRawCodePair {
                code: 73,
                value: "1".to_string(),
            });
            pairs.push(DxfRawCodePair {
                code: 97,
                value: "0".to_string(),
            });
        }
    }
}

fn rebuild_raw_hatch_header_pairs(h: &mut RawHatchEntity) {
    let mut out = Vec::new();
    let mut skip_codes = false;
    for p in &h.raw_pairs {
        match p.code {
            5 | 8 | 2 | 70 | 71 | 75 | 52 | 41 => {
                skip_codes = false;
            }
            _ => {
                if !skip_codes {
                    out.push(p.clone());
                }
            }
        }
    }
    let mut prefix = Vec::new();
    if let Some(ref handle) = h.handle {
        prefix.push(DxfRawCodePair {
            code: 5,
            value: handle.clone(),
        });
    }
    prefix.push(DxfRawCodePair {
        code: 100,
        value: "AcDbEntity".to_string(),
    });
    prefix.push(DxfRawCodePair {
        code: 8,
        value: h.layer.clone(),
    });
    if let Some(c) = h.color_index {
        prefix.push(DxfRawCodePair {
            code: 62,
            value: c.to_string(),
        });
    }
    prefix.push(DxfRawCodePair {
        code: 100,
        value: "AcDbHatch".to_string(),
    });
    prefix.push(DxfRawCodePair {
        code: 2,
        value: h.pattern_name.clone(),
    });
    prefix.push(DxfRawCodePair {
        code: 70,
        value: if h.solid_fill { "1" } else { "0" }.to_string(),
    });
    prefix.push(DxfRawCodePair {
        code: 71,
        value: if h.associative { "1" } else { "0" }.to_string(),
    });
    // Preserve loop pairs after code 91 (inclusive) and pattern metadata
    let tail: Vec<DxfRawCodePair> = out
        .into_iter()
        .filter(|p| p.code != 100 && p.code != 62)
        .collect();
    prefix.push(DxfRawCodePair {
        code: 75,
        value: h.hatch_style.to_string(),
    });
    prefix.push(DxfRawCodePair {
        code: 52,
        value: format!("{}", h.angle_deg),
    });
    prefix.push(DxfRawCodePair {
        code: 41,
        value: format!("{}", h.scale_or_spacing),
    });
    prefix.extend(tail);
    h.raw_pairs = prefix;
}

#[allow(clippy::too_many_arguments)]
fn exec_create_hatch_dxf(
    drawing: &mut Drawing,
    raw_hatches: &mut Vec<RawHatchEntity>,
    raw_unsupported: &[RawPreservedEntity],
    scale: f64,
    inv_scale: f64,
    outer_handles: &[String],
    island_handles: &[String],
    pattern_name: &str,
    pattern_scale: f64,
    pattern_angle_deg: f64,
    associative: bool,
    hatch_style_str: &str,
    layer: &str,
    color_index: Option<i16>,
    created: &mut Vec<String>,
) -> Result<(), DxfError> {
    ensure_dxf_min_r14(drawing);
    let mut loops = Vec::new();
    for h in outer_handles {
        loops.push((
            extract_closed_hatch_loop_from_handle(drawing, scale, h)?,
            true,
        ));
    }
    for h in island_handles {
        loops.push((
            extract_closed_hatch_loop_from_handle(drawing, scale, h)?,
            false,
        ));
    }

    let handle = allocate_next_raw_handle(drawing, raw_hatches, raw_unsupported);
    let solid_fill = pattern_name.eq_ignore_ascii_case("SOLID");
    let hatch_style = match hatch_style_str.to_ascii_lowercase().as_str() {
        "outer" => 1,
        "ignore" => 2,
        _ => 0,
    };

    let mut pairs = vec![
        DxfRawCodePair {
            code: 5,
            value: handle.clone(),
        },
        DxfRawCodePair {
            code: 100,
            value: "AcDbEntity".into(),
        },
        DxfRawCodePair {
            code: 8,
            value: layer.into(),
        },
    ];
    if let Some(c) = color_index {
        pairs.push(DxfRawCodePair {
            code: 62,
            value: c.to_string(),
        });
    }
    pairs.extend([
        DxfRawCodePair {
            code: 100,
            value: "AcDbHatch".into(),
        },
        DxfRawCodePair {
            code: 10,
            value: "0.0".into(),
        },
        DxfRawCodePair {
            code: 20,
            value: "0.0".into(),
        },
        DxfRawCodePair {
            code: 30,
            value: "0.0".into(),
        },
        DxfRawCodePair {
            code: 210,
            value: "0.0".into(),
        },
        DxfRawCodePair {
            code: 220,
            value: "0.0".into(),
        },
        DxfRawCodePair {
            code: 230,
            value: "1.0".into(),
        },
        DxfRawCodePair {
            code: 2,
            value: pattern_name.to_string(),
        },
        DxfRawCodePair {
            code: 70,
            value: if solid_fill { "1" } else { "0" }.into(),
        },
        DxfRawCodePair {
            code: 71,
            value: if associative { "1" } else { "0" }.into(),
        },
        DxfRawCodePair {
            code: 91,
            value: loops.len().to_string(),
        },
    ]);
    for (spec, is_outer) in &loops {
        append_hatch_loop_pairs(&mut pairs, spec, *is_outer, inv_scale);
    }
    pairs.extend([
        DxfRawCodePair {
            code: 75,
            value: hatch_style.to_string(),
        },
        DxfRawCodePair {
            code: 76,
            value: "1".into(),
        },
        DxfRawCodePair {
            code: 52,
            value: format!("{pattern_angle_deg}"),
        },
        DxfRawCodePair {
            code: 41,
            value: format!("{pattern_scale}"),
        },
        DxfRawCodePair {
            code: 98,
            value: "0".into(),
        },
    ]);

    raw_hatches.push(RawHatchEntity {
        handle: Some(handle.clone()),
        layer: layer.to_string(),
        color_index,
        pattern_name: pattern_name.to_string(),
        solid_fill,
        associative,
        hatch_style,
        angle_deg: pattern_angle_deg,
        scale_or_spacing: pattern_scale,
        elevation_raw: 0.0,
        normal: [0.0, 0.0, 1.0],
        boundary_loop_count: loops.len(),
        seed_point_count: 0,
        raw_bounds: None,
        in_block_name: None,
        sequence_index: usize::MAX,
        prev_entity_handle: None,
        next_entity_handle: None,
        raw_pairs: pairs,
    });
    created.push(handle);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_edit_hatch_dxf(
    raw_hatches: &mut [RawHatchEntity],
    inv_scale: f64,
    handles: &[String],
    pattern_name: Option<&str>,
    pattern_scale: Option<f64>,
    pattern_angle_deg: Option<f64>,
    hatch_style: Option<&str>,
    origin_pt_m: Option<[f64; 2]>,
    associative: Option<bool>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let target_set = normalize_handle_set(handles);
    let mut matched = 0usize;
    for rh in raw_hatches.iter_mut() {
        let Some(ref hh) = rh.handle else { continue };
        let nh = normalize_handle(hh);
        if !target_set.contains(&nh) {
            continue;
        }
        matched += 1;
        if let Some(pn) = pattern_name {
            rh.pattern_name = pn.to_string();
            rh.solid_fill = pn.eq_ignore_ascii_case("SOLID");
        }
        if let Some(ps) = pattern_scale {
            rh.scale_or_spacing = ps;
        }
        if let Some(pa) = pattern_angle_deg {
            rh.angle_deg = pa;
        }
        if let Some(hs) = hatch_style {
            rh.hatch_style = match hs.to_ascii_lowercase().as_str() {
                "outer" => 1,
                "ignore" => 2,
                _ => 0,
            };
        }
        if let Some(assoc) = associative {
            rh.associative = assoc;
        }
        if let Some(org) = origin_pt_m {
            let ox = org[0] * inv_scale;
            let oy = org[1] * inv_scale;
            for (idx, p) in rh.raw_pairs.iter_mut().enumerate() {
                if p.code == 98 {
                    let _ = (idx, ox, oy);
                    break;
                }
            }
        }
        rebuild_raw_hatch_header_pairs(rh);
        modified.push(nh);
    }
    if matched != target_set.len() {
        return Err(DxfError::MutationError(format!(
            "EditHatch expected {} HATCH handle(s), found {matched}",
            target_set.len()
        )));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_hatch_boundary_reconstruct_or_edit(
    drawing: &mut Drawing,
    raw_hatches: &mut [RawHatchEntity],
    scale: f64,
    inv_scale: f64,
    handle: &str,
    sub_action: &str,
    island_handles: &[String],
    loop_index: Option<i32>,
    reassociate_hatch: bool,
    target_layer: Option<&str>,
    created: &mut Vec<String>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let _ = reassociate_hatch;
    let nh = normalize_handle(handle);
    let hatch_pos = raw_hatches
        .iter()
        .position(|h| {
            h.handle
                .as_deref()
                .is_some_and(|s| normalize_handle(s) == nh)
        })
        .ok_or_else(|| DxfError::MutationError(format!("Hatch '{handle}' not found")))?;

    if sub_action == "reconstruct_boundary_entities" {
        let out_layer = target_layer
            .map(str::to_string)
            .unwrap_or_else(|| raw_hatches[hatch_pos].layer.clone());
        // Extract polyline loops (92=.. with 72/73/93 + 10/20[/42]) or circle loop (72=2 with 10/20/40) from raw_pairs
        let pairs = &raw_hatches[hatch_pos].raw_pairs;
        let mut idx = 0usize;
        let mut spawned = Vec::new();
        while idx < pairs.len() {
            if pairs[idx].code == 92 {
                let btype = pairs[idx].value.trim().parse::<i32>().unwrap_or(0);
                idx += 1;
                if (btype & 2) != 0 {
                    // Polyline loop
                    let mut n_verts = 0usize;
                    let mut pts = Vec::new();
                    let mut bulges = Vec::new();
                    let mut cx: Option<f64> = None;
                    while idx < pairs.len()
                        && pairs[idx].code != 97
                        && pairs[idx].code != 92
                        && pairs[idx].code != 75
                    {
                        match pairs[idx].code {
                            93 => n_verts = pairs[idx].value.trim().parse::<usize>().unwrap_or(0),
                            10 => cx = pairs[idx].value.trim().parse::<f64>().ok(),
                            20 => {
                                if let (Some(x), Ok(y)) =
                                    (cx.take(), pairs[idx].value.trim().parse::<f64>())
                                {
                                    pts.push((x, y));
                                    bulges.push(0.0);
                                }
                            }
                            42 => {
                                if let (Some(last), Ok(b)) =
                                    (bulges.last_mut(), pairs[idx].value.trim().parse::<f64>())
                                {
                                    *last = b;
                                }
                            }
                            _ => {}
                        }
                        idx += 1;
                    }
                    let _ = n_verts;
                    if pts.len() >= 3 {
                        let mut poly = LwPolyline::default();
                        poly.set_is_closed(true);
                        for ((x, y), b) in pts.into_iter().zip(bulges) {
                            poly.vertices.push(LwPolylineVertex {
                                x,
                                y,
                                bulge: b,
                                ..Default::default()
                            });
                        }
                        let mut ent = Entity::new(EntityType::LwPolyline(poly));
                        ent.common = make_common(&out_layer, None);
                        spawned.push(ent);
                    }
                } else {
                    // Edge loop (check for circle edge code 72 == 2 or line edges code 72 == 1)
                    let mut line_pts: Vec<(f64, f64)> = Vec::new();
                    let mut cx = None;
                    let mut cy = None;
                    let mut cr = None;
                    while idx < pairs.len()
                        && pairs[idx].code != 97
                        && pairs[idx].code != 92
                        && pairs[idx].code != 75
                    {
                        match pairs[idx].code {
                            10 => cx = pairs[idx].value.trim().parse::<f64>().ok(),
                            20 => {
                                cy = pairs[idx].value.trim().parse::<f64>().ok();
                                if cr.is_none() {
                                    if let (Some(px), Some(py)) = (cx, cy) {
                                        line_pts.push((px, py));
                                    }
                                }
                            }
                            40 => cr = pairs[idx].value.trim().parse::<f64>().ok(),
                            _ => {}
                        }
                        idx += 1;
                    }
                    if let (Some(x), Some(y), Some(r)) = (cx, cy, cr) {
                        let c = Circle::new(Point::new(x, y, 0.0), r);
                        let mut ent = Entity::new(EntityType::Circle(c));
                        ent.common = make_common(&out_layer, None);
                        spawned.push(ent);
                    } else if line_pts.len() >= 3 {
                        let mut poly = LwPolyline::default();
                        poly.set_is_closed(true);
                        for (x, y) in line_pts {
                            poly.vertices.push(LwPolylineVertex {
                                x,
                                y,
                                ..Default::default()
                            });
                        }
                        let mut ent = Entity::new(EntityType::LwPolyline(poly));
                        ent.common = make_common(&out_layer, None);
                        spawned.push(ent);
                    }
                }
            } else {
                idx += 1;
            }
        }
        if spawned.is_empty() {
            return Err(DxfError::MutationError(format!(
                "Hatch '{handle}' contains no reconstructible boundary loops"
            )));
        }
        for ent in spawned {
            created.push(ensure_unique_handles_on_add(drawing, ent));
        }
        return Ok(());
    }

    if sub_action == "add_island_loops" {
        let mut added_pairs = Vec::new();
        for ih in island_handles {
            let spec = extract_closed_hatch_loop_from_handle(drawing, scale, ih)?;
            append_hatch_loop_pairs(&mut added_pairs, &spec, false, inv_scale);
        }
        let rh = &mut raw_hatches[hatch_pos];
        let new_count = rh.boundary_loop_count + island_handles.len();
        rh.boundary_loop_count = new_count;
        if let Some(pos_75) = rh.raw_pairs.iter().position(|p| p.code == 75) {
            rh.raw_pairs.splice(pos_75..pos_75, added_pairs);
        } else {
            rh.raw_pairs.extend(added_pairs);
        }
        for p in &mut rh.raw_pairs {
            if p.code == 91 {
                p.value = new_count.to_string();
                break;
            }
        }
        modified.push(nh);
        return Ok(());
    }

    if sub_action == "remove_loop_at_index" {
        let target_idx = loop_index.unwrap_or(-1);
        let rh = &mut raw_hatches[hatch_pos];
        if target_idx < 0
            || (target_idx as usize) >= rh.boundary_loop_count
            || rh.boundary_loop_count <= 1
        {
            return Err(DxfError::MutationError(format!(
                "remove_loop_at_index invalid index {target_idx} on hatch with {} loop(s)",
                rh.boundary_loop_count
            )));
        }
        let mut cur_loop = -1isize;
        let mut start_pair = None;
        let mut end_pair = None;
        for (i, p) in rh.raw_pairs.iter().enumerate() {
            if p.code == 92 {
                cur_loop += 1;
                if cur_loop == target_idx as isize {
                    start_pair = Some(i);
                } else if cur_loop == (target_idx as isize) + 1 && start_pair.is_some() {
                    end_pair = Some(i);
                    break;
                }
            } else if start_pair.is_some() && p.code == 75 {
                end_pair = Some(i);
                break;
            }
        }
        let s = start_pair
            .ok_or_else(|| DxfError::MutationError("loop index not found in DXF pairs".into()))?;
        let e = end_pair.unwrap_or(rh.raw_pairs.len());
        rh.raw_pairs.drain(s..e);
        rh.boundary_loop_count -= 1;
        for p in &mut rh.raw_pairs {
            if p.code == 91 {
                p.value = rh.boundary_loop_count.to_string();
                break;
            }
        }
        modified.push(nh);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_boundary_trace_dxf(
    drawing: &mut Drawing,
    scale: f64,
    inv_scale: f64,
    seed_points_m: &[[f64; 3]],
    layer_filter: Option<&[String]>,
    detect_islands: bool,
    fuzz_tolerance_m: f64,
    target_layer: &str,
    color_index: Option<i16>,
    created: &mut Vec<String>,
) -> Result<(), DxfError> {
    let layer_set: Option<BTreeSet<String>> = layer_filter.map(|ls| {
        ls.iter()
            .map(|l| l.trim().to_ascii_uppercase())
            .filter(|l| !l.is_empty())
            .collect()
    });
    let tol = GeometricTolerance::default();
    let mut curves = Vec::new();
    for ent in drawing.entities() {
        let cad = convert_dxf_entity(ent, scale, &tol)?;
        if let Some(ref ls) = layer_set {
            if !ls.contains(&cad.layer.to_ascii_uppercase()) {
                continue;
            }
        }
        if let Some(c) = crate::analysis::cad_entity_to_curve2d(&cad) {
            curves.push(c);
        }
    }
    let seeds: Vec<Pt2> = seed_points_m
        .iter()
        .map(|p| Pt2::new(p[0], p[1]))
        .collect::<Result<_, _>>()
        .map_err(|e| DxfError::MutationError(e.to_string()))?;
    let (traced, failed) =
        trace_closed_boundary_loops_2d(&curves, &seeds, detect_islands, fuzz_tolerance_m)
            .map_err(|e| DxfError::MutationError(e.to_string()))?;
    if !failed.is_empty() {
        return Err(DxfError::MutationError(format!(
            "boundary_trace failed to enclose {} seed point(s): {:?}",
            failed.len(),
            failed
        )));
    }
    for loop_res in traced {
        let mut poly = LwPolyline::default();
        poly.set_is_closed(true);
        for v in loop_res.outer_vertices {
            poly.vertices.push(LwPolylineVertex {
                x: v.x * inv_scale,
                y: v.y * inv_scale,
                bulge: v.bulge,
                ..Default::default()
            });
        }
        let mut ent = Entity::new(EntityType::LwPolyline(poly));
        ent.common = make_common(target_layer, color_index);
        created.push(ensure_unique_handles_on_add(drawing, ent));
    }
    Ok(())
}

// =============================================================================
// CAD-X4 Layout, Viewport, Named View & ChangeSpace Helpers (#64-#70)
// =============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfLayoutRecord {
    pub name: String,
    pub tab_order: i32,
    pub is_model_type: bool,
    pub is_current: bool,
    pub plot_device: Option<String>,
    pub canonical_media_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfViewportRecord {
    pub handle: String,
    pub layout_name: String,
    pub layer: String,
    pub paper_center_mm: [f64; 2],
    pub paper_width_mm: f64,
    pub paper_height_mm: f64,
    pub model_view_center_m: [f64; 2],
    pub custom_scale: f64,
    pub scale_label: String,
    pub twist_angle_deg: f64,
    pub locked: bool,
    pub frozen_layers: Vec<String>,
    pub model_bbox_m: [f64; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfNamedView2dRecord {
    pub name: String,
    pub center_m: [f64; 2],
    pub width_m: f64,
    pub height_m: f64,
    pub bbox_m: [f64; 4],
    pub layer_state: Option<String>,
}

const CEMP_LAYOUT_PREFIX: &str = "CEMP_LAYOUT:";
const CEMP_VIEWPORT_PREFIX: &str = "CEMP_VIEWPORT:";
const CEMP_NAMEDVIEW_PREFIX: &str = "CEMP_NAMEDVIEW:";

/// Computes effective PaperSpace `Viewport.CustomScale` from an engineering scale ratio string
/// (e.g. `"1:50"` -> `0.02 * (drawing_unit_scale_m / 0.001)`) or explicit finite `custom_scale`.
pub fn parse_cadx4_scale_ratio(
    ratio: Option<&str>,
    custom_scale: Option<f64>,
    drawing_unit_scale_m: f64,
) -> Result<(f64, String), DxfError> {
    if let Some(cs) = custom_scale {
        if !cs.is_finite() || cs <= 0.0 {
            return Err(DxfError::MutationError(format!(
                "ERR_INVALID_SCALE: custom_scale must be finite and > 0, got {cs}"
            )));
        }
        return Ok((cs, ratio.unwrap_or("custom").to_string()));
    }
    let raw = ratio.ok_or_else(|| {
        DxfError::MutationError(
            "ERR_MISSING_SCALE: provide custom_scale (> 0) or standard_scale_ratio (e.g. '1:50')"
                .into(),
        )
    })?;
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() != 2 {
        return Err(DxfError::MutationError(format!(
            "ERR_INVALID_SCALE: standard_scale_ratio '{raw}' must have 'N:D' format"
        )));
    }
    let num: f64 = parts[0].trim().parse().map_err(|_| {
        DxfError::MutationError(format!("ERR_INVALID_SCALE: invalid numerator in '{raw}'"))
    })?;
    let den: f64 = parts[1].trim().parse().map_err(|_| {
        DxfError::MutationError(format!("ERR_INVALID_SCALE: invalid denominator in '{raw}'"))
    })?;
    if !num.is_finite() || !den.is_finite() || num <= 0.0 || den <= 0.0 {
        return Err(DxfError::MutationError(format!(
            "ERR_INVALID_SCALE: scale ratio '{raw}' must have positive numbers"
        )));
    }
    let factor = (drawing_unit_scale_m / 0.001).max(1e-6);
    Ok(((num / den) * factor, trimmed.to_string()))
}

fn read_xrecord_json<T: for<'de> Deserialize<'de>>(
    drawing: &Drawing,
    prefix: &str,
) -> Vec<(usize, String, T)> {
    let mut out = Vec::new();
    for (idx, obj) in drawing.objects().enumerate() {
        if let ObjectType::XRecordObject(ref xr) = obj.specific {
            let key = xr
                .data_pairs
                .iter()
                .find(|p| p.code == 1)
                .map(|p| p.value.to_string())
                .unwrap_or_default();
            if let Some(rest) = key.strip_prefix(prefix) {
                if let Some(payload) = xr
                    .data_pairs
                    .iter()
                    .find(|p| p.code == 300)
                    .map(|p| p.value.to_string())
                {
                    if let Ok(parsed) = serde_json::from_str::<T>(&payload) {
                        out.push((idx, rest.to_string(), parsed));
                    }
                }
            }
        }
    }
    out
}

fn upsert_xrecord_json<T: Serialize>(drawing: &mut Drawing, key: &str, value: &T) {
    let existing = drawing.objects().position(|o| {
        matches!(&o.specific, ObjectType::XRecordObject(xr) if xr.data_pairs.iter().any(|p| p.code == 1 && p.value.to_string().eq_ignore_ascii_case(key)))
    });
    if let Some(idx) = existing {
        let _ = drawing.remove_object(idx);
    }
    let payload = serde_json::to_string(value).unwrap_or_else(|_| "{}".into());
    let xr = XRecordObject {
        data_pairs: vec![CodePair::new_str(1, key), CodePair::new_str(300, &payload)],
        ..Default::default()
    };
    drawing.add_object(Object::new(ObjectType::XRecordObject(xr)));
}

fn remove_xrecord_key(drawing: &mut Drawing, key: &str) -> bool {
    let existing = drawing.objects().position(|o| {
        matches!(&o.specific, ObjectType::XRecordObject(xr) if xr.data_pairs.iter().any(|p| p.code == 1 && p.value.to_string().eq_ignore_ascii_case(key)))
    });
    if let Some(idx) = existing {
        let _ = drawing.remove_object(idx);
        true
    } else {
        false
    }
}

fn ensure_default_layouts_seeded(drawing: &mut Drawing) -> Vec<DxfLayoutRecord> {
    let mut existing: Vec<DxfLayoutRecord> = read_xrecord_json(drawing, CEMP_LAYOUT_PREFIX)
        .into_iter()
        .map(|(_, _, r)| r)
        .collect();
    if existing.is_empty() {
        let model = DxfLayoutRecord {
            name: "Model".into(),
            tab_order: 0,
            is_model_type: true,
            is_current: true,
            plot_device: None,
            canonical_media_name: None,
        };
        let layout1 = DxfLayoutRecord {
            name: "Layout1".into(),
            tab_order: 1,
            is_model_type: false,
            is_current: false,
            plot_device: None,
            canonical_media_name: None,
        };
        upsert_xrecord_json(drawing, &format!("{CEMP_LAYOUT_PREFIX}Model"), &model);
        upsert_xrecord_json(drawing, &format!("{CEMP_LAYOUT_PREFIX}Layout1"), &layout1);
        existing = vec![model, layout1];
    }
    existing.sort_by_key(|l| l.tab_order);
    existing
}

pub fn list_dxf_layouts(input_path: impl AsRef<Path>) -> Result<Vec<DxfLayoutRecord>, DxfError> {
    let doc = load_dxf_document(input_path)?;
    let mut existing: Vec<DxfLayoutRecord> = read_xrecord_json(&doc.drawing, CEMP_LAYOUT_PREFIX)
        .into_iter()
        .map(|(_, _, r)| r)
        .collect();
    if existing.is_empty() {
        existing.push(DxfLayoutRecord {
            name: "Model".into(),
            tab_order: 0,
            is_model_type: true,
            is_current: true,
            plot_device: None,
            canonical_media_name: None,
        });
        existing.push(DxfLayoutRecord {
            name: "Layout1".into(),
            tab_order: 1,
            is_model_type: false,
            is_current: false,
            plot_device: None,
            canonical_media_name: None,
        });
    }
    existing.sort_by_key(|l| l.tab_order);
    Ok(existing)
}

pub fn list_dxf_viewports(
    input_path: impl AsRef<Path>,
    layout_filter: Option<&str>,
) -> Result<Vec<DxfViewportRecord>, DxfError> {
    let doc = load_dxf_document(input_path)?;
    let mut items: Vec<DxfViewportRecord> = read_xrecord_json(&doc.drawing, CEMP_VIEWPORT_PREFIX)
        .into_iter()
        .map(|(_, _, r)| r)
        .collect();
    if let Some(lf) = layout_filter {
        items.retain(|v| v.layout_name.eq_ignore_ascii_case(lf));
    }
    items.sort_by(|a, b| a.handle.cmp(&b.handle));
    Ok(items)
}

pub fn list_dxf_named_views(
    input_path: impl AsRef<Path>,
    unit_override: Option<DxfDrawingUnits>,
) -> Result<Vec<DxfNamedView2dRecord>, DxfError> {
    let doc = load_dxf_document(input_path)?;
    let (_, scale) = resolve_drawing_units(&doc.drawing, unit_override)?;
    let layer_notes: BTreeMap<String, DxfNamedView2dRecord> =
        read_xrecord_json(&doc.drawing, CEMP_NAMEDVIEW_PREFIX)
            .into_iter()
            .map(|(_, k, v): (_, String, DxfNamedView2dRecord)| (k.to_ascii_uppercase(), v))
            .collect();
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for v in doc.drawing.views() {
        let up = v.name.to_ascii_uppercase();
        seen.insert(up.clone());
        if let Some(rec) = layer_notes.get(&up) {
            out.push(rec.clone());
        } else {
            let cx = v.view_center_point.x * scale;
            let cy = v.view_center_point.y * scale;
            let w = (v.view_width * scale).abs().max(1e-3);
            let h = (v.view_height * scale).abs().max(1e-3);
            out.push(DxfNamedView2dRecord {
                name: v.name.clone(),
                center_m: [cx, cy],
                width_m: w,
                height_m: h,
                bbox_m: [cx - w * 0.5, cy - h * 0.5, cx + w * 0.5, cy + h * 0.5],
                layer_state: None,
            });
        }
    }
    for (k, rec) in layer_notes {
        if !seen.contains(&k) {
            out.push(rec);
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn exec_layout_lifecycle_dxf(
    drawing: &mut Drawing,
    sub_action: &str,
    layout_name: &str,
    target_layout_name: Option<&str>,
    activate_after: bool,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let mut layouts = ensure_default_layouts_seeded(drawing);
    let set_current_flag = |d: &mut Drawing, recs: &mut [DxfLayoutRecord], active: &str| {
        for r in recs.iter_mut() {
            r.is_current = r.name.eq_ignore_ascii_case(active);
            upsert_xrecord_json(d, &format!("{CEMP_LAYOUT_PREFIX}{}", r.name), r);
        }
    };

    match sub_action {
        "create" => {
            if layouts
                .iter()
                .any(|l| l.name.eq_ignore_ascii_case(layout_name))
            {
                return Err(DxfError::MutationError(format!(
                    "LAYOUT_ALREADY_EXISTS: layout '{layout_name}' already exists"
                )));
            }
            let next_tab = layouts.iter().map(|l| l.tab_order).max().unwrap_or(0) + 1;
            let rec = DxfLayoutRecord {
                name: layout_name.to_string(),
                tab_order: next_tab,
                is_model_type: false,
                is_current: activate_after,
                plot_device: None,
                canonical_media_name: None,
            };
            upsert_xrecord_json(drawing, &format!("{CEMP_LAYOUT_PREFIX}{layout_name}"), &rec);
            layouts.push(rec);
            if activate_after {
                set_current_flag(drawing, &mut layouts, layout_name);
            }
            modified.push(format!("LAYOUT_CREATE:{layout_name}"));
        }
        "copy" => {
            let src = layouts
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case(layout_name))
                .cloned()
                .ok_or_else(|| {
                    DxfError::MutationError(format!("LAYOUT_NOT_FOUND: layout '{layout_name}'"))
                })?;
            let tgt = target_layout_name.unwrap();
            if layouts.iter().any(|l| l.name.eq_ignore_ascii_case(tgt)) {
                return Err(DxfError::MutationError(format!(
                    "LAYOUT_ALREADY_EXISTS: target layout '{tgt}' already exists"
                )));
            }
            let next_tab = layouts.iter().map(|l| l.tab_order).max().unwrap_or(0) + 1;
            let cloned = DxfLayoutRecord {
                name: tgt.to_string(),
                tab_order: next_tab,
                is_model_type: false,
                is_current: activate_after,
                plot_device: src.plot_device.clone(),
                canonical_media_name: src.canonical_media_name.clone(),
            };
            upsert_xrecord_json(drawing, &format!("{CEMP_LAYOUT_PREFIX}{tgt}"), &cloned);
            layouts.push(cloned);
            let src_vps: Vec<DxfViewportRecord> = read_xrecord_json(drawing, CEMP_VIEWPORT_PREFIX)
                .into_iter()
                .map(|(_, _, v)| v)
                .filter(|v: &DxfViewportRecord| v.layout_name.eq_ignore_ascii_case(layout_name))
                .collect();
            for mut vp in src_vps {
                let nh = next_vp_hex_handle(drawing);
                vp.handle = nh.clone();
                vp.layout_name = tgt.to_string();
                upsert_xrecord_json(drawing, &format!("{CEMP_VIEWPORT_PREFIX}{nh}"), &vp);
            }
            if activate_after {
                set_current_flag(drawing, &mut layouts, tgt);
            }
            modified.push(format!("LAYOUT_COPY:{tgt}"));
        }
        "rename" => {
            let mut src = layouts
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case(layout_name))
                .cloned()
                .ok_or_else(|| {
                    DxfError::MutationError(format!("LAYOUT_NOT_FOUND: layout '{layout_name}'"))
                })?;
            let tgt = target_layout_name.unwrap();
            if layouts.iter().any(|l| l.name.eq_ignore_ascii_case(tgt)) {
                return Err(DxfError::MutationError(format!(
                    "LAYOUT_ALREADY_EXISTS: target layout '{tgt}' already exists"
                )));
            }
            remove_xrecord_key(drawing, &format!("{CEMP_LAYOUT_PREFIX}{}", src.name));
            let old_name = src.name.clone();
            src.name = tgt.to_string();
            upsert_xrecord_json(drawing, &format!("{CEMP_LAYOUT_PREFIX}{tgt}"), &src);
            let vps: Vec<DxfViewportRecord> = read_xrecord_json(drawing, CEMP_VIEWPORT_PREFIX)
                .into_iter()
                .map(|(_, _, v)| v)
                .filter(|v: &DxfViewportRecord| v.layout_name.eq_ignore_ascii_case(&old_name))
                .collect();
            for mut vp in vps {
                vp.layout_name = tgt.to_string();
                upsert_xrecord_json(
                    drawing,
                    &format!("{CEMP_VIEWPORT_PREFIX}{}", vp.handle),
                    &vp,
                );
            }
            modified.push(format!("LAYOUT_RENAME:{tgt}"));
        }
        "delete" => {
            let ps_count = layouts.iter().filter(|l| !l.is_model_type).count();
            if ps_count <= 1 {
                return Err(DxfError::MutationError(
                    "ERR_PROTECTED_LAYOUT: cannot delete the last remaining PaperSpace layout"
                        .into(),
                ));
            }
            let target = layouts
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case(layout_name))
                .cloned()
                .ok_or_else(|| {
                    DxfError::MutationError(format!("LAYOUT_NOT_FOUND: layout '{layout_name}'"))
                })?;
            remove_xrecord_key(drawing, &format!("{CEMP_LAYOUT_PREFIX}{}", target.name));
            let vps: Vec<DxfViewportRecord> = read_xrecord_json(drawing, CEMP_VIEWPORT_PREFIX)
                .into_iter()
                .map(|(_, _, v)| v)
                .filter(|v: &DxfViewportRecord| v.layout_name.eq_ignore_ascii_case(&target.name))
                .collect();
            for vp in vps {
                remove_xrecord_key(drawing, &format!("{CEMP_VIEWPORT_PREFIX}{}", vp.handle));
            }
            modified.push(format!("LAYOUT_DELETE:{}", target.name));
        }
        "set_current" => {
            let target = layouts
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case(layout_name))
                .map(|l| l.name.clone())
                .ok_or_else(|| {
                    DxfError::MutationError(format!("LAYOUT_NOT_FOUND: layout '{layout_name}'"))
                })?;
            set_current_flag(drawing, &mut layouts, &target);
            modified.push(format!("LAYOUT_SET_CURRENT:{target}"));
        }
        _ => {}
    }
    Ok(())
}

fn next_vp_hex_handle(drawing: &mut Drawing) -> String {
    let mut base = allocate_next_raw_handle(drawing, &[], &[]);
    let mut num = u64::from_str_radix(&base, 16).unwrap_or(0x2000);
    let used: BTreeSet<String> =
        read_xrecord_json::<DxfViewportRecord>(drawing, CEMP_VIEWPORT_PREFIX)
            .into_iter()
            .map(|(_, k, _)| normalize_handle(&k))
            .collect();
    while used.contains(&format!("{:X}", num)) {
        num = num.saturating_add(1);
    }
    base = format!("{:X}", num);
    base
}

fn compute_viewport_model_footprint(
    paper_width_mm: f64,
    paper_height_mm: f64,
    model_center_m: [f64; 2],
    custom_scale: f64,
    drawing_scale_m: f64,
) -> [f64; 4] {
    let model_w_m = (paper_width_mm / custom_scale) * drawing_scale_m;
    let model_h_m = (paper_height_mm / custom_scale) * drawing_scale_m;
    [
        model_center_m[0] - model_w_m * 0.5,
        model_center_m[1] - model_h_m * 0.5,
        model_center_m[0] + model_w_m * 0.5,
        model_center_m[1] + model_h_m * 0.5,
    ]
}

#[allow(clippy::too_many_arguments)]
fn exec_viewport_create_dxf(
    drawing: &mut Drawing,
    scale_m: f64,
    layout_name: &str,
    paper_center_mm: [f64; 2],
    paper_width_mm: f64,
    paper_height_mm: f64,
    model_view_center_m: [f64; 2],
    standard_scale_ratio: Option<&str>,
    custom_scale: Option<f64>,
    twist_angle_deg: f64,
    locked: bool,
    frozen_layers: &[String],
    layer: &str,
    created: &mut Vec<String>,
) -> Result<(), DxfError> {
    let layouts = ensure_default_layouts_seeded(drawing);
    let canon_layout = layouts
        .iter()
        .find(|l| !l.is_model_type && l.name.eq_ignore_ascii_case(layout_name))
        .map(|l| l.name.clone())
        .ok_or_else(|| {
            DxfError::MutationError(format!(
                "LAYOUT_NOT_FOUND: PaperSpace layout '{layout_name}' not found"
            ))
        })?;
    let (eff_scale, label) = parse_cadx4_scale_ratio(standard_scale_ratio, custom_scale, scale_m)?;
    let vp_handle = next_vp_hex_handle(drawing);
    let rec = DxfViewportRecord {
        handle: vp_handle.clone(),
        layout_name: canon_layout,
        layer: layer.to_string(),
        paper_center_mm,
        paper_width_mm,
        paper_height_mm,
        model_view_center_m,
        custom_scale: eff_scale,
        scale_label: label,
        twist_angle_deg,
        locked,
        frozen_layers: frozen_layers.to_vec(),
        model_bbox_m: compute_viewport_model_footprint(
            paper_width_mm,
            paper_height_mm,
            model_view_center_m,
            eff_scale,
            scale_m,
        ),
    };
    upsert_xrecord_json(drawing, &format!("{CEMP_VIEWPORT_PREFIX}{vp_handle}"), &rec);
    created.push(vp_handle);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_viewport_inspect_scale_lock_dxf(
    drawing: &mut Drawing,
    scale_m: f64,
    layout_name: Option<&str>,
    viewport_handle: Option<&str>,
    inspect_only: bool,
    standard_scale_ratio: Option<&str>,
    custom_scale: Option<f64>,
    model_view_center_m: Option<[f64; 2]>,
    twist_angle_deg: Option<f64>,
    locked: Option<bool>,
    freeze_layers: Option<&[String]>,
    thaw_layers: Option<&[String]>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let mut vps: Vec<DxfViewportRecord> = read_xrecord_json(drawing, CEMP_VIEWPORT_PREFIX)
        .into_iter()
        .map(|(_, _, v)| v)
        .collect();
    if inspect_only {
        for v in vps.iter().filter(|v| {
            layout_name.is_none_or(|ln| v.layout_name.eq_ignore_ascii_case(ln))
                && viewport_handle
                    .is_none_or(|vh| normalize_handle(&v.handle) == normalize_handle(vh))
        }) {
            modified.push(format!("VIEWPORT_INSPECT:{}", v.handle));
        }
        if modified.is_empty() {
            modified.push("VIEWPORT_INSPECT:0".into());
        }
        return Ok(());
    }
    let target = viewport_handle.ok_or_else(|| {
        DxfError::MutationError(
            "ERR_MISSING_HANDLE: viewport_inspect_scale_lock edit requires viewport_handle".into(),
        )
    })?;
    let nh = normalize_handle(target);
    let vp = vps
        .iter_mut()
        .find(|v| normalize_handle(&v.handle) == nh)
        .ok_or_else(|| {
            DxfError::MutationError(format!("ENTITY_NOT_FOUND: viewport '{target}' not found"))
        })?;
    if standard_scale_ratio.is_some() || custom_scale.is_some() {
        let (eff, lbl) = parse_cadx4_scale_ratio(standard_scale_ratio, custom_scale, scale_m)?;
        vp.custom_scale = eff;
        vp.scale_label = lbl;
    }
    if let Some(mc) = model_view_center_m {
        vp.model_view_center_m = mc;
    }
    if let Some(tw) = twist_angle_deg {
        vp.twist_angle_deg = tw;
    }
    if let Some(lk) = locked {
        vp.locked = lk;
    }
    if let Some(fl) = freeze_layers {
        for l in fl {
            if !vp.frozen_layers.iter().any(|x| x.eq_ignore_ascii_case(l)) {
                vp.frozen_layers.push(l.clone());
            }
        }
    }
    if let Some(tl) = thaw_layers {
        vp.frozen_layers
            .retain(|x| !tl.iter().any(|t| t.eq_ignore_ascii_case(x)));
    }
    vp.model_bbox_m = compute_viewport_model_footprint(
        vp.paper_width_mm,
        vp.paper_height_mm,
        vp.model_view_center_m,
        vp.custom_scale,
        scale_m,
    );
    let key = format!("{CEMP_VIEWPORT_PREFIX}{}", vp.handle);
    let vp_clone = vp.clone();
    upsert_xrecord_json(drawing, &key, &vp_clone);
    modified.push(vp_clone.handle);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn exec_named_view_manage_dxf(
    drawing: &mut Drawing,
    inv_scale: f64,
    view_action: &str,
    view_name: Option<&str>,
    view_center_m: Option<[f64; 2]>,
    view_width_m: Option<f64>,
    view_height_m: Option<f64>,
    associated_layer_state: Option<&str>,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    match view_action {
        "list" | "restore_to_active_view" => {
            if view_action == "restore_to_active_view" {
                let vn = view_name.unwrap_or_default();
                let found = drawing.views().any(|v| v.name.eq_ignore_ascii_case(vn))
                    || read_xrecord_json::<DxfNamedView2dRecord>(drawing, CEMP_NAMEDVIEW_PREFIX)
                        .iter()
                        .any(|(_, k, _)| k.eq_ignore_ascii_case(vn));
                if !found {
                    return Err(DxfError::MutationError(format!(
                        "VIEW_NOT_FOUND: named view '{vn}' not found"
                    )));
                }
                modified.push(format!("VIEW_RESTORE:{vn}"));
            } else {
                modified.push("VIEW_LIST".into());
            }
        }
        "save" => {
            let vn = view_name.unwrap();
            let vc = view_center_m.unwrap();
            let vw = view_width_m.unwrap();
            let vh = view_height_m.unwrap();
            let view_pos = drawing
                .views()
                .position(|v| v.name.eq_ignore_ascii_case(vn));
            if let Some(pos) = view_pos {
                let _ = drawing.remove_view(pos);
            }
            let view = View {
                name: vn.to_string(),
                view_center_point: Point::new(vc[0] * inv_scale, vc[1] * inv_scale, 0.0),
                view_width: vw * inv_scale,
                view_height: vh * inv_scale,
                view_direction: Vector::z_axis(),
                target_point: Point::origin(),
                ..Default::default()
            };
            drawing.add_view(view);
            let rec = DxfNamedView2dRecord {
                name: vn.to_string(),
                center_m: vc,
                width_m: vw,
                height_m: vh,
                bbox_m: [
                    vc[0] - vw * 0.5,
                    vc[1] - vh * 0.5,
                    vc[0] + vw * 0.5,
                    vc[1] + vh * 0.5,
                ],
                layer_state: associated_layer_state.map(str::to_string),
            };
            upsert_xrecord_json(drawing, &format!("{CEMP_NAMEDVIEW_PREFIX}{vn}"), &rec);
            modified.push(format!("VIEW_SAVE:{vn}"));
        }
        "delete" => {
            let vn = view_name.unwrap();
            let mut removed = false;
            let view_pos = drawing
                .views()
                .position(|v| v.name.eq_ignore_ascii_case(vn));
            if let Some(pos) = view_pos {
                let _ = drawing.remove_view(pos);
                removed = true;
            }
            if remove_xrecord_key(drawing, &format!("{CEMP_NAMEDVIEW_PREFIX}{vn}")) {
                removed = true;
            }
            if !removed {
                return Err(DxfError::MutationError(format!(
                    "VIEW_NOT_FOUND: named view '{vn}' not found"
                )));
            }
            modified.push(format!("VIEW_DELETE:{vn}"));
        }
        _ => {}
    }
    Ok(())
}

fn exec_change_space_dxf(
    drawing: &mut Drawing,
    inv_scale: f64,
    source_handles: &[String],
    direction: &str,
    layout_name: &str,
    viewport_handle: &str,
    modified: &mut Vec<String>,
) -> Result<(), DxfError> {
    let vp_nh = normalize_handle(viewport_handle);
    let vp = read_xrecord_json::<DxfViewportRecord>(drawing, CEMP_VIEWPORT_PREFIX)
        .into_iter()
        .map(|(_, _, v)| v)
        .find(|v| normalize_handle(&v.handle) == vp_nh && v.layout_name.eq_ignore_ascii_case(layout_name))
        .ok_or_else(|| {
            DxfError::MutationError(format!(
                "VIEWPORT_NOT_FOUND: viewport '{viewport_handle}' on layout '{layout_name}' not found"
            ))
        })?;
    let to_paper = direction == "model_to_paper";
    let model_cx = vp.model_view_center_m[0] * inv_scale;
    let model_cy = vp.model_view_center_m[1] * inv_scale;
    let paper_cx = vp.paper_center_mm[0];
    let paper_cy = vp.paper_center_mm[1];
    let (src_cx, src_cy, dst_cx, dst_cy, s, angle_deg) = if to_paper {
        (
            model_cx,
            model_cy,
            paper_cx,
            paper_cy,
            vp.custom_scale,
            vp.twist_angle_deg,
        )
    } else {
        (
            paper_cx,
            paper_cy,
            model_cx,
            model_cy,
            1.0 / vp.custom_scale,
            -vp.twist_angle_deg,
        )
    };
    let angle_rad = angle_deg.to_radians();

    for raw_h in source_handles {
        let nh = normalize_handle(raw_h);
        let ent = drawing
            .entities_mut()
            .find(|e| format!("{:X}", e.common.handle.0) == nh)
            .ok_or_else(|| DxfError::MutationError(format!("Source handle '{raw_h}' not found")))?;
        transform_entity_translate(ent, -src_cx, -src_cy, 0.0)?;
        if angle_deg.abs() > 1e-12 {
            transform_entity_rotate(ent, 0.0, 0.0, angle_rad, angle_deg)?;
        }
        if (s - 1.0).abs() > 1e-12 {
            transform_entity_scale(ent, 0.0, 0.0, 0.0, s)?;
        }
        transform_entity_translate(ent, dst_cx, dst_cy, 0.0)?;
        ent.common.is_in_paper_space = to_paper;
        modified.push(nh);
    }
    Ok(())
}

// ============================================================================
// CAD-X6 (#84): Drawing Checkpoints / Rollback Snapshots
// ============================================================================

pub const DXF_CHECKPOINT_TOKEN_DOMAIN: &str = "cemp.dxf.checkpoint.v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfCheckpointEntry {
    pub checkpoint_id: String,
    pub doc_id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_unix_ms: u64,
    pub source_file_path: String,
    pub snapshot_file_path: String,
    pub snapshot_sha256: String,
    pub byte_size: usize,
    pub is_pre_restore_backup: bool,
    pub integrity_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfCheckpointManagePreviewRequest {
    pub checkpoint_action: String,
    #[serde(default)]
    pub doc_id: Option<String>,
    #[serde(default)]
    pub checkpoint_id: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub restore_target_path: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub expected_source_fingerprint: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_revision: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfCheckpointManagePreviewResponse {
    pub checkpoint_action: String,
    pub doc_id: String,
    pub checkpoint_root_dir: String,
    pub source_fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_checkpoint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_target_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_token: Option<String>,
    pub checkpoints: Vec<DxfCheckpointEntry>,
    pub diff_summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfCheckpointManageApplyRequest {
    pub checkpoint_action: String,
    #[serde(default)]
    pub doc_id: Option<String>,
    #[serde(default)]
    pub checkpoint_id: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub restore_target_path: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
    pub expected_source_fingerprint: String,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_revision: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfCheckpointManageApplyResponse {
    pub committed: bool,
    pub checkpoint_action: String,
    pub doc_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_restore_backup_checkpoint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_restore_backup_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_target_path: Option<String>,
    pub post_operation_fingerprint: String,
    pub checkpoints: Vec<DxfCheckpointEntry>,
    pub verification_summary: String,
}

fn unix_ms_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sanitize_checkpoint_slug(raw: &str, field_name: &str) -> Result<String, DxfError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains(':')
    {
        return Err(DxfError::MutationError(format!(
            "ERR_UNSAFE_PATH_SEGMENT: invalid {field_name} '{raw}'"
        )));
    }
    let slug: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if slug.trim_matches('_').is_empty() {
        return Err(DxfError::MutationError(format!(
            "ERR_INVALID_SEGMENT: {field_name} '{raw}' produces an empty identifier"
        )));
    }
    Ok(slug)
}

fn resolve_checkpoint_doc_id(file_path: &Path, doc_id: Option<&str>) -> Result<String, DxfError> {
    if let Some(explicit) = doc_id {
        if !explicit.trim().is_empty() {
            return sanitize_checkpoint_slug(explicit, "doc_id");
        }
    }
    let stem = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("drawing");
    sanitize_checkpoint_slug(stem, "doc_id")
}

fn resolve_checkpoint_root(
    input_path: &Path,
    workspace: Option<&Path>,
    doc_id: &str,
) -> Result<(std::path::PathBuf, std::path::PathBuf), DxfError> {
    let base_root = match workspace {
        Some(ws) => ws.to_path_buf(),
        None => input_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| std::path::PathBuf::from(".")),
    };
    let rel = format!(".cemp/cad_checkpoints/{doc_id}");
    let dir = resolve_safe_workspace_path(&base_root, &rel).map_err(|e| {
        DxfError::MutationError(format!(
            "ERR_WORKSPACE_PATH: checkpoint directory outside workspace: {e}"
        ))
    })?;
    Ok((base_root, dir))
}

fn verify_and_list_checkpoints(
    doc_dir: &Path,
) -> Result<(Vec<DxfCheckpointEntry>, Vec<String>), DxfError> {
    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    if !doc_dir.exists() {
        return Ok((entries, warnings));
    }
    for item in std::fs::read_dir(doc_dir).map_err(|e| DxfError::ParseError(e.to_string()))? {
        let entry = item.map_err(|e| DxfError::ParseError(e.to_string()))?;
        let subdir = entry.path();
        if !subdir.is_dir() {
            continue;
        }
        let meta_path = subdir.join("meta.json");
        if !meta_path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&meta_path).map_err(|e| {
            DxfError::ParseError(format!("Failed reading {}: {e}", meta_path.display()))
        })?;
        let mut meta: DxfCheckpointEntry = serde_json::from_str(&raw).map_err(|e| {
            DxfError::ParseError(format!(
                "Invalid checkpoint metadata {}: {e}",
                meta_path.display()
            ))
        })?;
        let snap_path = Path::new(&meta.snapshot_file_path);
        let verified = if snap_path.is_file() {
            match std::fs::read(snap_path) {
                Ok(bytes) => {
                    let actual_sha = compute_bytes_sha256(&bytes);
                    let ok = actual_sha.eq_ignore_ascii_case(&meta.snapshot_sha256);
                    if !ok {
                        warnings.push(format!(
                            "Checkpoint '{}' failed SHA-256 integrity verification (expected {}, got {}).",
                            meta.checkpoint_id, meta.snapshot_sha256, actual_sha
                        ));
                    }
                    ok
                }
                Err(_) => false,
            }
        } else {
            warnings.push(format!(
                "Checkpoint '{}' snapshot file '{}' is missing.",
                meta.checkpoint_id, meta.snapshot_file_path
            ));
            false
        };
        meta.integrity_verified = verified;
        entries.push(meta);
    }
    entries.sort_by(|a, b| {
        b.created_unix_ms
            .cmp(&a.created_unix_ms)
            .then_with(|| a.checkpoint_id.cmp(&b.checkpoint_id))
    });
    Ok((entries, warnings))
}

fn load_verified_checkpoint(
    doc_dir: &Path,
    checkpoint_id: &str,
) -> Result<(DxfCheckpointEntry, Vec<u8>), DxfError> {
    let clean_id = sanitize_checkpoint_slug(checkpoint_id, "checkpoint_id")?;
    let cp_dir = doc_dir.join(&clean_id);
    let meta_path = cp_dir.join("meta.json");
    if !meta_path.is_file() {
        return Err(DxfError::MutationError(format!(
            "CHECKPOINT_NOT_FOUND: checkpoint '{clean_id}' does not exist"
        )));
    }
    let raw = std::fs::read_to_string(&meta_path).map_err(|e| {
        DxfError::ParseError(format!("Failed reading '{}': {e}", meta_path.display()))
    })?;
    let mut meta: DxfCheckpointEntry = serde_json::from_str(&raw).map_err(|e| {
        DxfError::ParseError(format!("Invalid metadata '{}': {e}", meta_path.display()))
    })?;
    let snap_path = cp_dir.join("snapshot.dxf");
    let bytes = std::fs::read(&snap_path).map_err(|e| {
        DxfError::MutationError(format!(
            "CHECKPOINT_INTEGRITY_FAILED: missing snapshot '{}': {e}",
            snap_path.display()
        ))
    })?;
    let actual_sha = compute_bytes_sha256(&bytes);
    if !actual_sha.eq_ignore_ascii_case(&meta.snapshot_sha256) {
        return Err(DxfError::MutationError(format!(
            "CHECKPOINT_INTEGRITY_FAILED: SHA-256 mismatch for checkpoint '{clean_id}' (expected {}, got {actual_sha})",
            meta.snapshot_sha256
        )));
    }
    meta.integrity_verified = true;
    Ok((meta, bytes))
}

fn compute_checkpoint_plan_sha256(
    checkpoint_action: &str,
    doc_id: &str,
    checkpoint_id: Option<&str>,
    source_fingerprint: &str,
    snapshot_sha256: Option<&str>,
    restore_target_path: Option<&str>,
    overwrite: bool,
) -> Result<String, DxfError> {
    let payload = serde_json::json!({
        "domain": DXF_CHECKPOINT_TOKEN_DOMAIN,
        "checkpoint_action": checkpoint_action,
        "doc_id": doc_id,
        "checkpoint_id": checkpoint_id,
        "source_fingerprint": source_fingerprint,
        "snapshot_sha256": snapshot_sha256,
        "restore_target_path": restore_target_path,
        "overwrite": overwrite,
    });
    let serialized = serde_json::to_vec(&payload).map_err(|e| {
        DxfError::MutationError(format!("Checkpoint plan serialization error: {e}"))
    })?;
    Ok(compute_bytes_sha256(&serialized))
}

pub fn list_dxf_checkpoints(
    input_path: impl AsRef<Path>,
    workspace: Option<&Path>,
    doc_id: Option<&str>,
) -> Result<Vec<DxfCheckpointEntry>, DxfError> {
    let doc_id = resolve_checkpoint_doc_id(input_path.as_ref(), doc_id)?;
    let (_, doc_dir) = resolve_checkpoint_root(input_path.as_ref(), workspace, &doc_id)?;
    let (entries, _) = verify_and_list_checkpoints(&doc_dir)?;
    Ok(entries)
}

pub fn preview_dxf_checkpoint_manage(
    input_path: impl AsRef<Path>,
    workspace: Option<&Path>,
    request: &DxfCheckpointManagePreviewRequest,
) -> Result<DxfCheckpointManagePreviewResponse, DxfError> {
    let action = request.checkpoint_action.trim();
    if !matches!(
        action,
        "create" | "list" | "restore_as_copy" | "restore_in_place"
    ) {
        return Err(DxfError::MutationError(format!(
            "Unsupported checkpoint_action '{action}'. Expected create, list, restore_as_copy, or restore_in_place."
        )));
    }
    let doc = load_dxf_document(input_path.as_ref())?;
    if let Some(ref expected) = request.expected_source_fingerprint {
        if !expected.trim().is_empty() && !doc.fingerprint.eq_ignore_ascii_case(expected.trim()) {
            return Err(DxfError::StaleDrawingRevision {
                expected: expected.clone(),
                actual: doc.fingerprint,
            });
        }
    }

    let doc_id = resolve_checkpoint_doc_id(input_path.as_ref(), request.doc_id.as_deref())?;
    let (base_root, doc_dir) = resolve_checkpoint_root(input_path.as_ref(), workspace, &doc_id)?;
    let (existing, mut warnings) = verify_and_list_checkpoints(&doc_dir)?;

    if action == "list" {
        return Ok(DxfCheckpointManagePreviewResponse {
            checkpoint_action: action.to_string(),
            doc_id,
            checkpoint_root_dir: doc_dir.display().to_string(),
            source_fingerprint: doc.fingerprint,
            resolved_checkpoint_id: None,
            snapshot_sha256: None,
            restore_target_path: None,
            plan_sha256: None,
            preview_token: None,
            diff_summary: format!("Listed {} checkpoint(s)", existing.len()),
            checkpoints: existing,
            warnings,
        });
    }

    let (resolved_cp_id, target_snapshot_sha, resolved_restore_rel) = match action {
        "create" => {
            let cp_id = match request.checkpoint_id.as_deref() {
                Some(id) if !id.trim().is_empty() => sanitize_checkpoint_slug(id, "checkpoint_id")?,
                _ => {
                    let ts = unix_ms_now();
                    let short = &doc.fingerprint[..doc.fingerprint.len().min(8)];
                    format!("cp-{ts}-{short}")
                }
            };
            if doc_dir.join(&cp_id).exists() {
                return Err(DxfError::MutationError(format!(
                    "Checkpoint '{cp_id}' already exists for doc_id '{doc_id}'"
                )));
            }
            (cp_id, doc.fingerprint.clone(), None)
        }
        "restore_as_copy" => {
            let cp_id = request.checkpoint_id.as_deref().ok_or_else(|| {
                DxfError::MutationError("restore_as_copy requires checkpoint_id".into())
            })?;
            let (meta, _) = load_verified_checkpoint(&doc_dir, cp_id)?;
            let target_rel = request
                .restore_target_path
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    DxfError::MutationError("restore_as_copy requires restore_target_path".into())
                })?;
            let dest = resolve_safe_workspace_path(&base_root, target_rel).map_err(|e| {
                DxfError::MutationError(format!("ERR_WORKSPACE_PATH: restore_target_path: {e}"))
            })?;
            if dest.exists() && !request.overwrite {
                return Err(DxfError::MutationError(format!(
                    "Restore target '{}' already exists and overwrite=false",
                    dest.display()
                )));
            }
            (
                meta.checkpoint_id,
                meta.snapshot_sha256,
                Some(target_rel.to_string()),
            )
        }
        "restore_in_place" => {
            let cp_id = request.checkpoint_id.as_deref().ok_or_else(|| {
                DxfError::MutationError("restore_in_place requires checkpoint_id".into())
            })?;
            let (meta, _) = load_verified_checkpoint(&doc_dir, cp_id)?;
            warnings.push(
                "restore_in_place will create a mandatory pre-restore backup checkpoint before overwriting the active DXF."
                    .into(),
            );
            (meta.checkpoint_id, meta.snapshot_sha256, None)
        }
        _ => unreachable!(),
    };

    let plan_sha256 = compute_checkpoint_plan_sha256(
        action,
        &doc_id,
        Some(&resolved_cp_id),
        &doc.fingerprint,
        Some(&target_snapshot_sha),
        resolved_restore_rel.as_deref(),
        request.overwrite,
    )?;
    let preview_token = SignedApprovalToken::issue(
        DXF_CHECKPOINT_TOKEN_DOMAIN,
        &plan_sha256,
        request.project_id.as_deref(),
        request.project_revision,
        DEFAULT_APPROVAL_TTL_SECONDS,
    )
    .map_err(DxfError::MutationError)?;

    let summary = format!(
        "Checkpoint action='{action}' doc_id='{doc_id}' checkpoint_id='{resolved_cp_id}' sha256={target_snapshot_sha}"
    );
    Ok(DxfCheckpointManagePreviewResponse {
        checkpoint_action: action.to_string(),
        doc_id,
        checkpoint_root_dir: doc_dir.display().to_string(),
        source_fingerprint: doc.fingerprint,
        resolved_checkpoint_id: Some(resolved_cp_id),
        snapshot_sha256: Some(target_snapshot_sha),
        restore_target_path: resolved_restore_rel,
        plan_sha256: Some(plan_sha256),
        preview_token: Some(preview_token),
        checkpoints: existing,
        diff_summary: summary,
        warnings,
    })
}

#[allow(clippy::too_many_arguments)]
fn write_verified_checkpoint_entry(
    doc_dir: &Path,
    cp_id: &str,
    doc_id: &str,
    label: &str,
    note: Option<String>,
    source_file_path: &Path,
    bytes: &[u8],
    is_pre_restore_backup: bool,
) -> Result<DxfCheckpointEntry, DxfError> {
    let cp_dir = doc_dir.join(cp_id);
    std::fs::create_dir_all(&cp_dir).map_err(|e| DxfError::ParseError(e.to_string()))?;
    let snap_path = cp_dir.join("snapshot.dxf");
    let sha = compute_bytes_sha256(bytes);
    write_file_atomically(&snap_path, bytes)
        .map_err(|e| DxfError::ExportError(format!("Failed writing checkpoint snapshot: {e}")))?;
    let readback = std::fs::read(&snap_path)
        .map_err(|e| DxfError::ExportVerificationFailed(format!("Readback failed: {e}")))?;
    if !compute_bytes_sha256(&readback).eq_ignore_ascii_case(&sha) {
        return Err(DxfError::ExportVerificationFailed(format!(
            "Checkpoint snapshot readback SHA-256 mismatch at {}",
            snap_path.display()
        )));
    }
    let meta = DxfCheckpointEntry {
        checkpoint_id: cp_id.to_string(),
        doc_id: doc_id.to_string(),
        label: label.to_string(),
        note,
        created_unix_ms: unix_ms_now(),
        source_file_path: source_file_path.display().to_string(),
        snapshot_file_path: snap_path.display().to_string(),
        snapshot_sha256: sha,
        byte_size: bytes.len(),
        is_pre_restore_backup,
        integrity_verified: true,
    };
    let meta_json = serde_json::to_vec_pretty(&meta)
        .map_err(|e| DxfError::ExportError(format!("Metadata serialization error: {e}")))?;
    write_file_atomically(&cp_dir.join("meta.json"), &meta_json)
        .map_err(|e| DxfError::ExportError(format!("Failed writing checkpoint metadata: {e}")))?;
    Ok(meta)
}

pub fn apply_dxf_checkpoint_manage(
    input_path: impl AsRef<Path>,
    workspace: Option<&Path>,
    request: &DxfCheckpointManageApplyRequest,
) -> Result<DxfCheckpointManageApplyResponse, DxfError> {
    if !request.approved {
        return Err(DxfError::MutationError(
            "Checkpoint apply requires approved=true".into(),
        ));
    }
    if request.approval_reference.trim().is_empty() {
        return Err(DxfError::MutationError(
            "Checkpoint apply requires non-empty approval_reference".into(),
        ));
    }
    let action = request.checkpoint_action.trim();
    if !matches!(action, "create" | "restore_as_copy" | "restore_in_place") {
        return Err(DxfError::MutationError(format!(
            "Unsupported apply checkpoint_action '{action}'"
        )));
    }

    let doc = load_dxf_document(input_path.as_ref())?;
    if !doc
        .fingerprint
        .eq_ignore_ascii_case(request.expected_source_fingerprint.trim())
    {
        return Err(DxfError::StaleDrawingRevision {
            expected: request.expected_source_fingerprint.clone(),
            actual: doc.fingerprint,
        });
    }

    let doc_id = resolve_checkpoint_doc_id(input_path.as_ref(), request.doc_id.as_deref())?;
    let (base_root, doc_dir) = resolve_checkpoint_root(input_path.as_ref(), workspace, &doc_id)?;

    match action {
        "create" => {
            let cp_id = match request.checkpoint_id.as_deref() {
                Some(id) if !id.trim().is_empty() => sanitize_checkpoint_slug(id, "checkpoint_id")?,
                _ => {
                    return Err(DxfError::MutationError(
                        "create apply requires resolved checkpoint_id from preview".into(),
                    ))
                }
            };
            let plan_sha256 = compute_checkpoint_plan_sha256(
                action,
                &doc_id,
                Some(&cp_id),
                &doc.fingerprint,
                Some(&doc.fingerprint),
                None,
                request.overwrite,
            )?;
            SignedApprovalToken::verify_and_consume(
                workspace,
                &request.preview_token,
                DXF_CHECKPOINT_TOKEN_DOMAIN,
                &plan_sha256,
                request.project_id.as_deref(),
                request.project_revision,
            )
            .map_err(DxfError::MutationError)?;
            if doc_dir.join(&cp_id).exists() {
                return Err(DxfError::MutationError(format!(
                    "Checkpoint '{cp_id}' already exists"
                )));
            }
            let meta = write_verified_checkpoint_entry(
                &doc_dir,
                &cp_id,
                &doc_id,
                request.label.as_deref().unwrap_or(&cp_id),
                request.note.clone(),
                input_path.as_ref(),
                &doc.bytes,
                false,
            )?;
            let (all, _) = verify_and_list_checkpoints(&doc_dir)?;
            Ok(DxfCheckpointManageApplyResponse {
                committed: true,
                checkpoint_action: action.to_string(),
                doc_id,
                checkpoint_id: Some(meta.checkpoint_id),
                snapshot_file_path: Some(meta.snapshot_file_path),
                snapshot_sha256: Some(meta.snapshot_sha256.clone()),
                pre_restore_backup_checkpoint_id: None,
                pre_restore_backup_sha256: None,
                restored_target_path: None,
                post_operation_fingerprint: doc.fingerprint,
                checkpoints: all,
                verification_summary: format!(
                    "Created verified checkpoint sha256={}",
                    meta.snapshot_sha256
                ),
            })
        }
        "restore_as_copy" => {
            let cp_id = request.checkpoint_id.as_deref().ok_or_else(|| {
                DxfError::MutationError("restore_as_copy requires checkpoint_id".into())
            })?;
            let (meta, snap_bytes) = load_verified_checkpoint(&doc_dir, cp_id)?;
            let target_rel = request
                .restore_target_path
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    DxfError::MutationError("restore_as_copy requires restore_target_path".into())
                })?;
            let dest = resolve_safe_workspace_path(&base_root, target_rel).map_err(|e| {
                DxfError::MutationError(format!("ERR_WORKSPACE_PATH: restore_target_path: {e}"))
            })?;
            if dest.exists() && !request.overwrite {
                return Err(DxfError::MutationError(format!(
                    "Restore target '{}' already exists and overwrite=false",
                    dest.display()
                )));
            }
            let plan_sha256 = compute_checkpoint_plan_sha256(
                action,
                &doc_id,
                Some(&meta.checkpoint_id),
                &doc.fingerprint,
                Some(&meta.snapshot_sha256),
                Some(target_rel),
                request.overwrite,
            )?;
            SignedApprovalToken::verify_and_consume(
                workspace,
                &request.preview_token,
                DXF_CHECKPOINT_TOKEN_DOMAIN,
                &plan_sha256,
                request.project_id.as_deref(),
                request.project_revision,
            )
            .map_err(DxfError::MutationError)?;
            write_file_atomically(&dest, &snap_bytes).map_err(|e| {
                DxfError::ExportError(format!(
                    "Failed writing restore copy '{}': {e}",
                    dest.display()
                ))
            })?;
            let readback = load_dxf_document(&dest)?;
            if !readback
                .fingerprint
                .eq_ignore_ascii_case(&meta.snapshot_sha256)
            {
                return Err(DxfError::ExportVerificationFailed(format!(
                    "Restored copy SHA-256 mismatch (expected {}, got {})",
                    meta.snapshot_sha256, readback.fingerprint
                )));
            }
            let (all, _) = verify_and_list_checkpoints(&doc_dir)?;
            Ok(DxfCheckpointManageApplyResponse {
                committed: true,
                checkpoint_action: action.to_string(),
                doc_id,
                checkpoint_id: Some(meta.checkpoint_id),
                snapshot_file_path: Some(meta.snapshot_file_path),
                snapshot_sha256: Some(meta.snapshot_sha256),
                pre_restore_backup_checkpoint_id: None,
                pre_restore_backup_sha256: None,
                restored_target_path: Some(dest.display().to_string()),
                post_operation_fingerprint: readback.fingerprint,
                checkpoints: all,
                verification_summary: format!("Restored verified copy to '{}'", dest.display()),
            })
        }
        "restore_in_place" => {
            let cp_id = request.checkpoint_id.as_deref().ok_or_else(|| {
                DxfError::MutationError("restore_in_place requires checkpoint_id".into())
            })?;
            let (meta, snap_bytes) = load_verified_checkpoint(&doc_dir, cp_id)?;
            let plan_sha256 = compute_checkpoint_plan_sha256(
                action,
                &doc_id,
                Some(&meta.checkpoint_id),
                &doc.fingerprint,
                Some(&meta.snapshot_sha256),
                None,
                request.overwrite,
            )?;
            SignedApprovalToken::verify_and_consume(
                workspace,
                &request.preview_token,
                DXF_CHECKPOINT_TOKEN_DOMAIN,
                &plan_sha256,
                request.project_id.as_deref(),
                request.project_revision,
            )
            .map_err(DxfError::MutationError)?;

            let backup_id = format!(
                "pre-restore-{}-{}",
                unix_ms_now(),
                &doc.fingerprint[..doc.fingerprint.len().min(8)]
            );
            let backup_meta = write_verified_checkpoint_entry(
                &doc_dir,
                &backup_id,
                &doc_id,
                &format!("Pre-restore backup before {}", meta.checkpoint_id),
                Some(format!(
                    "Automatic backup before restoring {}",
                    meta.checkpoint_id
                )),
                input_path.as_ref(),
                &doc.bytes,
                true,
            )?;

            write_file_atomically(input_path.as_ref(), &snap_bytes).map_err(|e| {
                DxfError::ExportError(format!(
                    "Failed overwriting active DXF during restore_in_place: {e}"
                ))
            })?;
            let readback = load_dxf_document(input_path.as_ref())?;
            if !readback
                .fingerprint
                .eq_ignore_ascii_case(&meta.snapshot_sha256)
            {
                return Err(DxfError::ExportVerificationFailed(format!(
                    "In-place restore SHA-256 mismatch (expected {}, got {})",
                    meta.snapshot_sha256, readback.fingerprint
                )));
            }
            let (all, _) = verify_and_list_checkpoints(&doc_dir)?;
            Ok(DxfCheckpointManageApplyResponse {
                committed: true,
                checkpoint_action: action.to_string(),
                doc_id,
                checkpoint_id: Some(meta.checkpoint_id),
                snapshot_file_path: Some(meta.snapshot_file_path),
                snapshot_sha256: Some(meta.snapshot_sha256),
                pre_restore_backup_checkpoint_id: Some(backup_meta.checkpoint_id),
                pre_restore_backup_sha256: Some(backup_meta.snapshot_sha256),
                restored_target_path: Some(input_path.as_ref().display().to_string()),
                post_operation_fingerprint: readback.fingerprint,
                checkpoints: all,
                verification_summary: format!(
                    "Created pre-restore backup '{}' and restored active DXF in-place.",
                    backup_id
                ),
            })
        }
        _ => unreachable!(),
    }
}
