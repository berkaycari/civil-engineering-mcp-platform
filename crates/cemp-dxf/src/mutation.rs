use crate::cad_model::{resolve_drawing_units, DxfDimensionSubtype, DxfVertex2D};
use crate::error::DxfError;
use crate::query::{load_dxf_document, MAX_DXF_QUERY_LIMIT};
use crate::raw_scan::{
    classify_dxf_entity, compute_bytes_sha256, DxfEntitySupportClass, DxfOrderedEntityToken,
    DxfPreservationSummary, RawHatchEntity, RawPreservedEntity,
};
use crate::units::DxfDrawingUnits;
use cemp_project::security::{
    write_file_atomically, SignedApprovalToken, DEFAULT_APPROVAL_TTL_SECONDS,
};
use dxf::entities::{
    Arc, Attribute, Circle, Entity, EntityCommon, EntityType, Insert, Line, LwPolyline,
    RadialDimension, RotatedDimension, Text,
};
use dxf::enums::DimensionType;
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
        }
    }

    Ok((created, modified, erased))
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
        EntityType::LwPolyline(poly) => {
            for v in &mut poly.vertices {
                let (x, y) = mirror_xy(v.x, v.y, p1, p2);
                v.x = x;
                v.y = y;
                v.bulge = -v.bulge;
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
