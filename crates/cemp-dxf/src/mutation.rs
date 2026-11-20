use crate::cad_model::{
    convert_dxf_entity, resolve_drawing_units, DxfDimensionSubtype, DxfVertex2D,
};
use crate::error::DxfError;
use crate::query::{load_dxf_document, MAX_DXF_QUERY_LIMIT};
use crate::raw_scan::{
    classify_dxf_entity, compute_bytes_sha256, DxfEntitySupportClass, DxfOrderedEntityToken,
    DxfPreservationSummary, RawHatchEntity, RawPreservedEntity,
};
use crate::units::DxfDrawingUnits;
use cemp_geometry::topology2d::{
    audit_topology_2d, break_curve_2d, chamfer_lines_2d, compute_divide_or_measure_points_2d,
    compute_polar_array_transforms, compute_rectangular_array_transforms, extend_curve_2d,
    fillet_lines_2d, fillet_polyline_2d, join_curves_to_polyline_2d, polyline_to_atomic_curves,
    reverse_polyline_vertices, simplify_polyline_rdp, trim_curve_2d, Curve2d, EndSelector, Pt2,
    TopologyAuditEntity, TrimResult2d, Vertex2d,
};
use cemp_geometry::GeometricTolerance;
use cemp_project::security::{
    write_file_atomically, SignedApprovalToken, DEFAULT_APPROVAL_TTL_SECONDS,
};
use dxf::entities::{
    Arc, Attribute, Circle, Ellipse, Entity, EntityCommon, EntityType, Insert, Line, LwPolyline,
    ModelPoint, RadialDimension, Ray, RotatedDimension, Solid, Spline, Text, XLine,
};
use dxf::enums::{AcadVersion, DimensionType};
use dxf::tables::Layer;
use dxf::{Color, Drawing, LwPolylineVertex, Point, Vector};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const DXF_BATCH_APPLY_TOKEN_DOMAIN: &str = "cemp.dxf.batch.apply.v1";
pub const DEFAULT_DXF_MUTATION_CHUNK_SIZE: usize = 500;
pub const MAX_DXF_MUTATION_CHUNK_SIZE: usize = 1_000;
pub const MAX_DXF_BATCH_TOTAL_OPERATIONS: usize = 25_000;

type ChunkOpHandles = (Vec<String>, Vec<String>, Vec<String>);

/// Strict closed enum of typed headless DXF mutation operations (all coordinates/lengths in SI meters,
/// angles in degrees unless explicitly suffixed `_rad`).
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

    let known_blocks: BTreeSet<String> = doc.drawing.blocks().map(|b| b.name.clone()).collect();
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

    let known_linetypes: BTreeSet<String> = doc
        .drawing
        .line_types()
        .map(|lt| lt.name.to_ascii_uppercase())
        .chain(
            ["CONTINUOUS", "BYLAYER", "BYBLOCK"]
                .into_iter()
                .map(str::to_string),
        )
        .collect();
    let known_layers: BTreeSet<String> = doc
        .drawing
        .layers()
        .map(|l| l.name.to_ascii_uppercase())
        .collect();

    let mut erased_in_plan: BTreeSet<String> = BTreeSet::new();
    for op in &request.operations {
        match op {
            DxfMutationOp::CreateLayer { linetype, .. } => {
                if let Some(ref lt) = linetype {
                    if !known_linetypes.contains(&lt.to_ascii_uppercase()) {
                        return Err(DxfError::MutationError(format!(
                            "CreateLayer references missing linetype '{lt}'"
                        )));
                    }
                }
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
        let mut working_layer_flags = layer_flags.clone();
        let bytes_before_chunk = serialize_drawing_with_preserved(
            &drawing,
            &PreservedSerializeContext {
                raw_hatches: &working_hatches,
                raw_unsupported: &working_unsupported,
                block_hatches: &block_hatches,
                block_unsupported: &block_unsupported,
                model_order: &model_order,
                block_order: &block_order,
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
            execute_chunk_ops(
                &mut working_drawing,
                &mut working_hatches,
                &mut working_unsupported,
                &mut working_layer_flags,
                inv_scale,
                slice,
            )
        })();

        match chunk_exec {
            Ok((c_handles, m_handles, e_handles)) => {
                let staged_bytes = serialize_drawing_with_preserved(
                    &working_drawing,
                    &PreservedSerializeContext {
                        raw_hatches: &working_hatches,
                        raw_unsupported: &working_unsupported,
                        block_hatches: &block_hatches,
                        block_unsupported: &block_unsupported,
                        model_order: &model_order,
                        block_order: &block_order,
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
                    &block_order,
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

fn execute_chunk_ops(
    drawing: &mut Drawing,
    raw_hatches: &mut Vec<RawHatchEntity>,
    raw_unsupported: &mut Vec<RawPreservedEntity>,
    layer_flags: &mut BTreeMap<String, crate::raw_scan::RawLayerMeta>,
    inv_scale: f64,
    ops: &[DxfMutationOp],
) -> Result<ChunkOpHandles, DxfError> {
    let mut created = Vec::new();
    let mut modified = Vec::new();
    let mut erased = Vec::new();

    let known_linetypes: BTreeSet<String> = drawing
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
