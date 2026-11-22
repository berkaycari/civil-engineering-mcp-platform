//! AutoCAD worker registration, prerequisite checks, and typed M5.2 bridge contracts.

use crate::workers::registry::{
    EnvironmentPolicy, RegisteredWorkerSpec, RuntimePrerequisiteChecker, WorkerConcurrencyPolicy,
    WorkerRegistry, WorkerRegistryError, WorkerRestartPolicy, DEFAULT_CANCELLATION_GRACE_MS,
    DEFAULT_MAX_STDERR_LINES, DEFAULT_SHUTDOWN_TIMEOUT_MS, DEFAULT_STARTUP_TIMEOUT_MS,
};
use cemp_adapter_api::{
    ApplicationTarget, CapabilityContract, IdempotencyClassification, PermissionScope,
    PlatformConstraint, RetryClassification, SupportedArch, SupportedOs, WorkerRuntime,
    DEFAULT_MAX_IPC_FRAME_BYTES,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Registered worker identifier for the CEMP AutoCAD .NET worker shim.
pub const AUTOCAD_WORKER_ID: &str = "cemp-autocad";

/// M5.2 capability: list running AutoCAD instances with the CEMP plugin loaded.
pub const CAP_AUTOCAD_INSTANCE_LIST: &str = "autocad.instance.list";

/// M5.2 capability: list open documents and drawing state in a running AutoCAD instance.
pub const CAP_AUTOCAD_DOCUMENT_LIST: &str = "autocad.document.list";

/// M5.3 capability: perform typed, bounded, read-only inspection of AutoCAD drawing entities.
pub const CAP_AUTOCAD_DRAWING_INSPECT: &str = "autocad.drawing.inspect";

/// M5.4 capability: preview drawing changes and compute cryptographic preview token.
pub const CAP_AUTOCAD_DRAWING_PREVIEW_CHANGE: &str = "autocad.drawing.preview_change";

/// M5.4 capability: apply approved drawing changes inside a single transaction with readback.
pub const CAP_AUTOCAD_DRAWING_APPLY_CHANGE: &str = "autocad.drawing.apply_change";

/// M5.4 capability: export a copy of the active drawing to DXF in staging directory.
pub const CAP_AUTOCAD_DRAWING_EXPORT_DXF_COPY: &str = "autocad.drawing.export_dxf_copy";

/// H3.4 capability: paginated & filtered read-only query of AutoCAD drawing entities.
pub const CAP_AUTOCAD_DRAWING_QUERY_ENTITIES: &str = "autocad.drawing.query_entities";

/// H3.4 capability: inspect layers (frozen/locked/visual), blocks, cyclic references, annotations, layouts, and xrefs.
pub const CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT: &str =
    "autocad.drawing.annotations_and_blocks_inspect";

/// H3.4 capability: preview chunked AutoCAD drafting edits and issue single-use HMAC-SHA256 token.
pub const CAP_AUTOCAD_DRAWING_EDIT_PREVIEW: &str = "autocad.drawing.edit_preview";

/// H3.4 capability: apply approved chunked AutoCAD drafting edits with readback verification.
pub const CAP_AUTOCAD_DRAWING_EDIT_APPLY: &str = "autocad.drawing.edit_apply";

/// H3.5 capability: preview AutoCAD document/sheet lifecycle operations.
pub const CAP_AUTOCAD_DOCUMENT_PREVIEW: &str = "autocad.document.preview";

/// H3.5 capability: apply approved AutoCAD document/sheet lifecycle operations with backups & verification.
pub const CAP_AUTOCAD_DOCUMENT_APPLY: &str = "autocad.document.apply";

/// CAD-X1 capability: read-only geometric intersection and OSNAP computation.
pub const CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE: &str = "autocad.drawing.measure_and_analyze";

/// CAD-X1 capability: read-only 2D topology gap, overlap, and collision QA audit.
pub const CAP_AUTOCAD_DRAWING_QA_AND_COMPARE: &str = "autocad.drawing.qa_and_compare";

/// CAD-X2 capability: preview AutoCAD layer, linetype, textstyle, and dimstyle/tablestyle governance ops.
pub const CAP_AUTOCAD_LAYER_STYLE_PREVIEW: &str = "autocad.layer_style.preview";

/// CAD-X2 capability: apply approved AutoCAD layer and style governance ops with readback verification.
pub const CAP_AUTOCAD_LAYER_STYLE_APPLY: &str = "autocad.layer_style.apply";

/// CAD-X2 capability: preview AutoCAD block, attribute, WBLOCK export, and external XREF operations.
pub const CAP_AUTOCAD_BLOCK_XREF_PREVIEW: &str = "autocad.block_xref.preview";

/// CAD-X2 capability: apply approved AutoCAD block, attribute, WBLOCK export, and external XREF operations.
pub const CAP_AUTOCAD_BLOCK_XREF_APPLY: &str = "autocad.block_xref.apply";

/// CAD-X3 capability: read-only window/polygon/fence, visual, annotation, and deep text search selection.
pub const CAP_AUTOCAD_SELECT_AND_FILTER: &str = "autocad.drawing.select_and_filter";

/// CAD-X4 capability: preview PaperSpace layout, page setup, viewport, change_space, and multi-layout PDF ops.
pub const CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW: &str = "autocad.layout_viewport.preview";

/// CAD-X4 capability: apply approved PaperSpace layout, page setup, viewport, change_space, and batch PDF ops.
pub const CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY: &str = "autocad.layout_viewport.apply";

/// Environment variable overriding the per-user AutoCAD instance discovery directory.
pub const AUTOCAD_INSTANCE_DIR_ENV: &str = "CEMP_AUTOCAD_INSTANCE_DIR";

/// Default install location detected on the reference workstation for AutoCAD 2027.
pub const DEFAULT_AUTOCAD_2027_INSTALL_DIR: &str = r"D:\Autocad\AutoCAD 2027";

// -----------------------------------------------------------------------------
// Typed M5.2 Instance & Document Discovery DTOs
// -----------------------------------------------------------------------------

/// Per-instance discovery record written by the in-process AutoCAD plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutoCadInstanceRecord {
    pub schema_version: String,
    pub instance_id: String,
    pub pid: u32,
    pub process_start_time_utc_filetime: i64,
    pub process_start_time_utc: String,
    pub executable_path: String,
    pub product_name: String,
    pub product_series: String,
    pub product_version: String,
    pub hosted_runtime: String,
    pub plugin_version: String,
    pub bridge_protocol_version: String,
    pub pipe_name: String,
    pub handshake_nonce_hex: String,
}

/// Summary of a discovered AutoCAD instance returned by `autocad.instance.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiscoveredInstanceSummary {
    pub instance_id: String,
    pub pid: u32,
    pub process_start_time_utc: String,
    pub executable_path: String,
    pub product_name: String,
    pub product_series: String,
    pub product_version: String,
    pub hosted_runtime: String,
    pub plugin_version: String,
    pub bridge_reachable: bool,
}

/// Diagnostic entry for a stale, malformed, or unsupported instance record file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkippedInstanceDiagnostic {
    pub record_file: String,
    pub reason_code: String,
    pub message: String,
}

/// Request payload for `autocad.instance.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InstanceListRequest {
    #[serde(default)]
    pub include_unreachable: bool,
}

/// Response payload for `autocad.instance.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InstanceListResponse {
    pub instances: Vec<DiscoveredInstanceSummary>,
    pub skipped_records: Vec<SkippedInstanceDiagnostic>,
}

/// Request payload for `autocad.document.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentListRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
}

/// Summary of an open document in a running AutoCAD instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutoCadDocumentSummary {
    pub document_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_path: Option<String>,
    pub is_active: bool,
    pub is_read_only: bool,
    pub insunits_code: i32,
    pub insunits_name: String,
    pub dbmod: i32,
    pub edit_counter: i64,
    pub is_quiescent: bool,
    pub command_in_progress: String,
}

/// Response payload for `autocad.document.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentListResponse {
    pub instance_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_document_id: Option<String>,
    pub documents: Vec<AutoCadDocumentSummary>,
}

// -----------------------------------------------------------------------------
// Typed M5.3 Drawing Inspection DTOs
// -----------------------------------------------------------------------------

/// Request payload for `autocad.drawing.inspect`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawingInspectRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_size: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_cap: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
}

/// Summary of an AutoCAD layer extracted during inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutoCadLayerSummary {
    pub name: String,
    pub is_off: bool,
    pub is_frozen: bool,
    pub is_locked: bool,
    pub color_index: i16,
    pub linetype: String,
}

/// Raw coordinates of a 2D line segment in AutoCAD WCS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RawLineEntityDto {
    pub start: Vec<f64>,
    pub end: Vec<f64>,
}

/// Raw parameters of a 2D circle in AutoCAD WCS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RawCircleEntityDto {
    pub center: Vec<f64>,
    pub radius: f64,
    pub normal: Vec<f64>,
}

/// Raw parameters of a 2D arc in AutoCAD WCS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RawArcEntityDto {
    pub center: Vec<f64>,
    pub radius: f64,
    pub start_angle_rad: f64,
    pub end_angle_rad: f64,
    pub start_point: Vec<f64>,
    pub end_point: Vec<f64>,
    pub normal: Vec<f64>,
}

/// Single vertex of an AutoCAD lightweight polyline (LWPOLYLINE).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RawPolylineVertexDto {
    pub x: f64,
    pub y: f64,
    pub bulge: f64,
}

/// Raw parameters of an AutoCAD lightweight polyline (LWPOLYLINE).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RawPolylineEntityDto {
    pub vertices: Vec<RawPolylineVertexDto>,
    pub is_closed: bool,
    pub elevation: f64,
    pub constant_width: f64,
    pub normal: Vec<f64>,
}

/// Raw AutoCAD entity extracted by the in-process plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RawAutoCadEntityDto {
    pub handle: String,
    #[serde(rename = "type")]
    pub entity_type: String,
    pub layer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_index: Option<i16>,
    pub coordinate_space: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<RawLineEntityDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circle: Option<RawCircleEntityDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<RawArcEntityDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polyline: Option<RawPolylineEntityDto>,
}

/// Diagnostic record for an entity not supported for 2D inspection in M5.3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnsupportedEntityDiagnosticDto {
    pub handle: String,
    #[serde(rename = "type")]
    pub entity_type: String,
    pub layer: String,
    pub reason_code: String,
    pub message: String,
}

/// Entity inventory and category counts ensuring strict reconciliation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InspectionEntityCounts {
    pub total_entities: i32,
    pub supported_entities: i32,
    pub unsupported_entities: i32,
    pub skipped_entities: i32,
    #[serde(default)]
    pub counts_by_type: BTreeMap<String, i32>,
}

impl InspectionEntityCounts {
    pub fn reconciles(&self) -> bool {
        self.total_entities
            == self.supported_entities + self.unsupported_entities + self.skipped_entities
    }
}

/// Response payload from `autocad.drawing.inspect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawingInspectResponse {
    pub product_name: String,
    pub product_version: String,
    pub instance_id: String,
    pub document_id: String,
    pub document_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_path: Option<String>,
    pub is_active: bool,
    pub is_read_only: bool,
    pub insunits_code: i32,
    pub insunits_name: String,
    pub unit_source: String,
    pub coordinate_system: String,
    pub dbmod: i32,
    pub edit_counter: i64,
    pub drawing_state_digest: String,
    pub layers: Vec<AutoCadLayerSummary>,
    pub counts: InspectionEntityCounts,
    pub entities: Vec<RawAutoCadEntityDto>,
    pub unsupported_entities: Vec<UnsupportedEntityDiagnosticDto>,
    pub has_more: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation_token: Option<String>,
}

// -----------------------------------------------------------------------------
// Typed M5.4 Mutation DTOs
// -----------------------------------------------------------------------------

pub const MAX_BATCH_OPERATIONS: usize = 1000;
pub const MAX_REASSIGN_HANDLES: usize = 1000;
pub const MAX_LAYER_NAME_LEN: usize = 255;
pub const GEOMETRIC_TOLERANCE: f64 = 1e-9;
pub const MIN_GEOMETRIC_COORD: f64 = -1e9;
pub const MAX_GEOMETRIC_COORD: f64 = 1e9;
pub const MIN_RADIUS: f64 = 1e-6;
pub const MAX_RADIUS: f64 = 1e9;

pub const FORBIDDEN_LAYER_CHARS: &[char] =
    &['<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', '='];

/// Operation payload to create a new layer with validated properties.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateLayerMutationDto {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linetype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineweight: Option<i32>,
}

impl CreateLayerMutationDto {
    pub fn validate(&self) -> Result<(), String> {
        let trimmed = self.name.trim();
        if trimmed.is_empty() {
            return Err("Layer name cannot be empty or whitespace.".to_string());
        }
        if trimmed.len() > MAX_LAYER_NAME_LEN {
            return Err(format!(
                "Layer name '{}' exceeds maximum length {}.",
                trimmed, MAX_LAYER_NAME_LEN
            ));
        }
        if trimmed.contains(FORBIDDEN_LAYER_CHARS) {
            return Err(format!(
                "Layer name '{}' contains forbidden AutoCAD characters (<>/\\\":;?*|=).",
                trimmed
            ));
        }
        if let Some(ci) = self.color_index {
            if !(1..=255).contains(&ci) {
                return Err(format!(
                    "AutoCAD Color Index (ACI) must be between 1 and 255, got {}.",
                    ci
                ));
            }
        }
        Ok(())
    }
}

/// Operation payload to create a 2D line segment in model space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateLineMutationDto {
    pub start: Vec<f64>,
    pub end: Vec<f64>,
    pub layer: String,
}

impl CreateLineMutationDto {
    pub fn validate(&self) -> Result<(), String> {
        if self.start.len() < 2 || self.start.len() > 3 {
            return Err("Line start coordinate must have 2 or 3 elements.".to_string());
        }
        if self.end.len() < 2 || self.end.len() > 3 {
            return Err("Line end coordinate must have 2 or 3 elements.".to_string());
        }
        for (i, &v) in self.start.iter().enumerate() {
            if !v.is_finite() || !(MIN_GEOMETRIC_COORD..=MAX_GEOMETRIC_COORD).contains(&v) {
                return Err(format!(
                    "Line start[{}] is non-finite or out of allowable range: {}",
                    i, v
                ));
            }
        }
        for (i, &v) in self.end.iter().enumerate() {
            if !v.is_finite() || !(MIN_GEOMETRIC_COORD..=MAX_GEOMETRIC_COORD).contains(&v) {
                return Err(format!(
                    "Line end[{}] is non-finite or out of allowable range: {}",
                    i, v
                ));
            }
        }
        let dx = self.end[0] - self.start[0];
        let dy = self.end[1] - self.start[1];
        let dz = (if self.end.len() > 2 { self.end[2] } else { 0.0 })
            - (if self.start.len() > 2 {
                self.start[2]
            } else {
                0.0
            });
        let dist_sq = dx * dx + dy * dy + dz * dz;
        if dist_sq < GEOMETRIC_TOLERANCE * GEOMETRIC_TOLERANCE {
            return Err("Line start and end points must be distinct; length is zero.".to_string());
        }
        if self.layer.trim().is_empty() {
            return Err("Line layer cannot be empty.".to_string());
        }
        Ok(())
    }
}

/// Operation payload to create a 2D circle in model space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateCircleMutationDto {
    pub center: Vec<f64>,
    pub radius: f64,
    pub layer: String,
}

impl CreateCircleMutationDto {
    pub fn validate(&self) -> Result<(), String> {
        if self.center.len() < 2 || self.center.len() > 3 {
            return Err("Circle center coordinate must have 2 or 3 elements.".to_string());
        }
        for (i, &v) in self.center.iter().enumerate() {
            if !v.is_finite() || !(MIN_GEOMETRIC_COORD..=MAX_GEOMETRIC_COORD).contains(&v) {
                return Err(format!(
                    "Circle center[{}] is non-finite or out of range: {}",
                    i, v
                ));
            }
        }
        if !self.radius.is_finite() || self.radius < MIN_RADIUS || self.radius > MAX_RADIUS {
            return Err(format!(
                "Circle radius must be positive, finite, and in [{}, {}], got {}.",
                MIN_RADIUS, MAX_RADIUS, self.radius
            ));
        }
        if self.layer.trim().is_empty() {
            return Err("Circle layer cannot be empty.".to_string());
        }
        Ok(())
    }
}

/// Operation payload to create a 2D arc in model space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateArcMutationDto {
    pub center: Vec<f64>,
    pub radius: f64,
    pub start_angle_rad: f64,
    pub end_angle_rad: f64,
    pub layer: String,
}

impl CreateArcMutationDto {
    pub fn validate(&self) -> Result<(), String> {
        if self.center.len() < 2 || self.center.len() > 3 {
            return Err("Arc center coordinate must have 2 or 3 elements.".to_string());
        }
        for (i, &v) in self.center.iter().enumerate() {
            if !v.is_finite() || !(MIN_GEOMETRIC_COORD..=MAX_GEOMETRIC_COORD).contains(&v) {
                return Err(format!(
                    "Arc center[{}] is non-finite or out of range: {}",
                    i, v
                ));
            }
        }
        if !self.radius.is_finite() || self.radius < MIN_RADIUS || self.radius > MAX_RADIUS {
            return Err(format!(
                "Arc radius must be positive, finite, and in [{}, {}], got {}.",
                MIN_RADIUS, MAX_RADIUS, self.radius
            ));
        }
        if !self.start_angle_rad.is_finite() || !self.end_angle_rad.is_finite() {
            return Err("Arc angles must be finite.".to_string());
        }
        if (self.start_angle_rad - self.end_angle_rad).abs() < GEOMETRIC_TOLERANCE {
            return Err(
                "Arc start and end angles cannot be identical; use a Circle instead.".to_string(),
            );
        }
        if self.layer.trim().is_empty() {
            return Err("Arc layer cannot be empty.".to_string());
        }
        Ok(())
    }
}

/// Single vertex of an AutoCAD lightweight polyline (LWPOLYLINE) for creation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolylineVertexMutationDto {
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulge: Option<f64>,
}

impl PolylineVertexMutationDto {
    pub fn validate(&self) -> Result<(), String> {
        if !self.x.is_finite() || !(MIN_GEOMETRIC_COORD..=MAX_GEOMETRIC_COORD).contains(&self.x) {
            return Err(format!(
                "Polyline vertex X is non-finite or out of range: {}",
                self.x
            ));
        }
        if !self.y.is_finite() || !(MIN_GEOMETRIC_COORD..=MAX_GEOMETRIC_COORD).contains(&self.y) {
            return Err(format!(
                "Polyline vertex Y is non-finite or out of range: {}",
                self.y
            ));
        }
        if let Some(b) = self.bulge {
            if !b.is_finite() {
                return Err(format!("Polyline vertex bulge is non-finite: {}", b));
            }
        }
        Ok(())
    }
}

/// Operation payload to create an AutoCAD lightweight polyline (LWPOLYLINE) in model space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePolylineMutationDto {
    pub vertices: Vec<PolylineVertexMutationDto>,
    pub is_closed: bool,
    pub layer: String,
}

impl CreatePolylineMutationDto {
    pub fn validate(&self) -> Result<(), String> {
        if self.vertices.len() < 2 {
            return Err("Polyline must have at least 2 vertices.".to_string());
        }
        for v in &self.vertices {
            v.validate()?;
        }
        if self.layer.trim().is_empty() {
            return Err("Polyline layer cannot be empty.".to_string());
        }
        Ok(())
    }
}

/// Operation payload to reassign the layer of explicitly identified entities by handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReassignLayerMutationDto {
    pub handles: Vec<String>,
    pub target_layer: String,
}

impl ReassignLayerMutationDto {
    pub fn validate(&self) -> Result<(), String> {
        if self.handles.is_empty() {
            return Err("Layer reassignment handles list cannot be empty.".to_string());
        }
        if self.handles.len() > MAX_REASSIGN_HANDLES {
            return Err(format!(
                "Reassignment handles count ({}) exceeds maximum limit ({}).",
                self.handles.len(),
                MAX_REASSIGN_HANDLES
            ));
        }
        for h in &self.handles {
            if h.trim().is_empty() {
                return Err("Handle cannot be empty or whitespace.".to_string());
            }
        }
        if self.target_layer.trim().is_empty() {
            return Err("Target layer cannot be empty.".to_string());
        }
        Ok(())
    }
}

/// Closed batch container holding typed AutoCAD drawing mutation operations.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawingMutationBatchDto {
    #[serde(default)]
    pub layers: Vec<CreateLayerMutationDto>,
    #[serde(default)]
    pub lines: Vec<CreateLineMutationDto>,
    #[serde(default)]
    pub circles: Vec<CreateCircleMutationDto>,
    #[serde(default)]
    pub arcs: Vec<CreateArcMutationDto>,
    #[serde(default)]
    pub polylines: Vec<CreatePolylineMutationDto>,
    #[serde(default)]
    pub layer_reassignments: Vec<ReassignLayerMutationDto>,
}

impl DrawingMutationBatchDto {
    pub fn total_operations_count(&self) -> usize {
        self.layers.len()
            + self.lines.len()
            + self.circles.len()
            + self.arcs.len()
            + self.polylines.len()
            + self.layer_reassignments.len()
    }

    pub fn validate(&self) -> Result<(), String> {
        let count = self.total_operations_count();
        if count == 0 {
            return Err("Mutation batch must contain at least one operation.".to_string());
        }
        if count > MAX_BATCH_OPERATIONS {
            return Err(format!(
                "Mutation batch operation count ({}) exceeds limit ({}).",
                count, MAX_BATCH_OPERATIONS
            ));
        }

        for l in &self.layers {
            l.validate()?;
        }
        for l in &self.lines {
            l.validate()?;
        }
        for c in &self.circles {
            c.validate()?;
        }
        for a in &self.arcs {
            a.validate()?;
        }
        for p in &self.polylines {
            p.validate()?;
        }
        let mut total_handles = 0;
        for r in &self.layer_reassignments {
            r.validate()?;
            total_handles += r.handles.len();
            if total_handles > MAX_REASSIGN_HANDLES {
                return Err(format!(
                    "Total handles across all reassignments exceeds limit ({}).",
                    MAX_REASSIGN_HANDLES
                ));
            }
        }
        Ok(())
    }
}

/// Request payload for `autocad.drawing.preview_change`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawingPreviewRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<String>,
    pub batch: DrawingMutationBatchDto,
}

/// Response payload from `autocad.drawing.preview_change`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawingPreviewResponse {
    pub instance_id: String,
    pub document_id: String,
    pub document_name: String,
    pub drawing_state_digest: String,
    pub dbmod: i32,
    pub edit_counter: i64,
    pub preview_token: String,
    pub token_expires_utc: String,
    pub planned_operations_count: usize,
    pub operations_summary: Vec<String>,
    pub diff_summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<String>>,
}

/// Request payload for `autocad.drawing.apply_change`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawingApplyRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    pub document_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<String>,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    pub batch: DrawingMutationBatchDto,
}

/// In-process readback verification summary returned by apply_change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadbackVerificationDto {
    pub verified_created_count: usize,
    pub verified_reassigned_count: usize,
    pub geometry_verified: bool,
    #[serde(default)]
    pub details: Vec<String>,
}

/// Response payload from `autocad.drawing.apply_change`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawingApplyResponse {
    pub instance_id: String,
    pub document_id: String,
    pub transaction_state: String,
    #[serde(default)]
    pub created_handles: BTreeMap<String, String>,
    #[serde(default)]
    pub reassigned_handles: Vec<String>,
    pub readback_verification: ReadbackVerificationDto,
    pub updated_drawing_state_digest: String,
    pub updated_dbmod: i32,
    pub updated_edit_counter: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<String>>,
}

/// Request payload for `autocad.drawing.export_dxf_copy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportDxfCopyRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    pub target_path: String,
}

/// Response payload from `autocad.drawing.export_dxf_copy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportDxfCopyResponse {
    pub instance_id: String,
    pub document_id: String,
    pub exported_path: String,
    pub file_size_bytes: u64,
    pub sha256_hex: String,
}

// -----------------------------------------------------------------------------
// Prerequisite Checker & Worker Specification Builder
// -----------------------------------------------------------------------------

/// Prerequisite checker verifying Windows x86_64 host platform and optional AutoCAD installation paths.
#[derive(Debug, Clone, Default)]
pub struct AutoCadPrerequisiteChecker {
    pub required_autocad_executable: Option<PathBuf>,
}

impl AutoCadPrerequisiteChecker {
    pub fn new() -> Self {
        Self {
            required_autocad_executable: None,
        }
    }

    pub fn with_required_autocad_executable(path: impl Into<PathBuf>) -> Self {
        Self {
            required_autocad_executable: Some(path.into()),
        }
    }
}

impl RuntimePrerequisiteChecker for AutoCadPrerequisiteChecker {
    fn check_prerequisites(
        &self,
        spec: &RegisteredWorkerSpec,
        platform: PlatformConstraint,
    ) -> Result<(), String> {
        let windows_x64 = PlatformConstraint::new(SupportedOs::Windows, SupportedArch::X86_64);
        if platform != windows_x64 {
            return Err(format!(
                "AutoCAD worker requires Windows/x86_64 (current platform: {}/{})",
                platform.os, platform.arch
            ));
        }

        if !spec.supported_platforms.contains(&platform) {
            return Err(format!(
                "platform {}/{} not in worker supported_platforms",
                platform.os, platform.arch
            ));
        }

        if let Some(acad_exe) = &self.required_autocad_executable {
            if !acad_exe.is_file() {
                return Err(format!(
                    "Required AutoCAD executable not found at '{}'",
                    acad_exe.display()
                ));
            }
        }

        Ok(())
    }
}

/// Returns the M5.2 capability contracts advertised and allowed for `cemp-autocad`.
pub fn autocad_m5_2_capabilities() -> Vec<CapabilityContract> {
    let win_x64 = vec![PlatformConstraint::new(
        SupportedOs::Windows,
        SupportedArch::X86_64,
    )];

    vec![
        CapabilityContract {
            id: CAP_AUTOCAD_INSTANCE_LIST.to_string(),
            description: "List running AutoCAD instances with the CEMP in-process plugin loaded."
                .to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.autocad.instance.list.in.v1".to_string(),
            output_schema_id: "cemp.autocad.instance.list.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: win_x64.clone(),
        },
        CapabilityContract {
            id: CAP_AUTOCAD_DOCUMENT_LIST.to_string(),
            description: "List open documents and drawing state in a running AutoCAD instance."
                .to_string(),
            required_permission: PermissionScope::ReadOnly,
            requires_approval: false,
            supports_preview: false,
            input_schema_id: "cemp.autocad.document.list.in.v1".to_string(),
            output_schema_id: "cemp.autocad.document.list.out.v1".to_string(),
            idempotency: IdempotencyClassification::IdempotentReadOnly,
            retry_policy: RetryClassification::SafeReadOnlyRetry,
            platform_constraints: win_x64,
        },
    ]
}

/// Returns all M5 capability contracts advertised and allowed for `cemp-autocad` (including M5.3 drawing inspection).
pub fn autocad_m5_capabilities() -> Vec<CapabilityContract> {
    let mut caps = autocad_m5_2_capabilities();
    let win_x64 = vec![PlatformConstraint::new(
        SupportedOs::Windows,
        SupportedArch::X86_64,
    )];
    caps.push(CapabilityContract {
        id: CAP_AUTOCAD_DRAWING_INSPECT.to_string(),
        description: "Perform typed, bounded, read-only inspection of AutoCAD drawing entities and layer state."
            .to_string(),
        required_permission: PermissionScope::ReadOnly,
        requires_approval: false,
        supports_preview: false,
        input_schema_id: "cemp.autocad.drawing.inspect.in.v1".to_string(),
        output_schema_id: "cemp.autocad.drawing.inspect.out.v1".to_string(),
        idempotency: IdempotencyClassification::IdempotentReadOnly,
        retry_policy: RetryClassification::SafeReadOnlyRetry,
        platform_constraints: win_x64.clone(),
    });
    caps.push(CapabilityContract {
        id: CAP_AUTOCAD_DRAWING_PREVIEW_CHANGE.to_string(),
        description: "Preview safe drawing mutations and bind cryptographic preview token on active AutoCAD drawing.".to_string(),
        required_permission: PermissionScope::MutationPreview,
        requires_approval: false,
        supports_preview: false,
        input_schema_id: "cemp.autocad.drawing.preview_change.in.v1".to_string(),
        output_schema_id: "cemp.autocad.drawing.preview_change.out.v1".to_string(),
        idempotency: IdempotencyClassification::IdempotentMutation,
        retry_policy: RetryClassification::NeverRetryAutomatically,
        platform_constraints: win_x64.clone(),
    });
    caps.push(CapabilityContract {
        id: CAP_AUTOCAD_DRAWING_APPLY_CHANGE.to_string(),
        description: "Apply approved drawing mutations inside a single AutoCAD transaction with readback verification.".to_string(),
        required_permission: PermissionScope::MutationApply,
        requires_approval: true,
        supports_preview: true,
        input_schema_id: "cemp.autocad.drawing.apply_change.in.v1".to_string(),
        output_schema_id: "cemp.autocad.drawing.apply_change.out.v1".to_string(),
        idempotency: IdempotencyClassification::NonIdempotentMutation,
        retry_policy: RetryClassification::ReconciliationRequiredBeforeRetry,
        platform_constraints: win_x64.clone(),
    });
    caps.push(CapabilityContract {
        id: CAP_AUTOCAD_DRAWING_EXPORT_DXF_COPY.to_string(),
        description: "Export a DXF copy of active AutoCAD drawing into staging directory for host-side verification.".to_string(),
        required_permission: PermissionScope::DeliverableExport,
        requires_approval: true,
        supports_preview: false,
        input_schema_id: "cemp.autocad.drawing.export_dxf_copy.in.v1".to_string(),
        output_schema_id: "cemp.autocad.drawing.export_dxf_copy.out.v1".to_string(),
        idempotency: IdempotencyClassification::IdempotentMutation,
        retry_policy: RetryClassification::NeverRetryAutomatically,
        platform_constraints: win_x64,
    });
    caps
}

/// Builds the default `EnvironmentPolicy` for the `cemp-autocad` worker shim.
pub fn default_autocad_environment_policy() -> EnvironmentPolicy {
    EnvironmentPolicy {
        inherit_parent_env: false,
        include_platform_runtime_defaults: true,
        allowlisted_parent_vars: vec![
            "LOCALAPPDATA".to_string(),
            "APPDATA".to_string(),
            "USERPROFILE".to_string(),
            "ProgramFiles".to_string(),
            "CommonProgramFiles".to_string(),
            "DOTNET_ROOT".to_string(),
            AUTOCAD_INSTANCE_DIR_ENV.to_string(),
            "CEMP_AUTOCAD_ALLOW_TEST_HOST".to_string(),
        ],
        fixed_env: BTreeMap::new(),
    }
}

/// Returns all AutoCAD worker capabilities including M5 baseline + H3 entity/edit/lifecycle capabilities.
pub fn autocad_capabilities() -> Vec<CapabilityContract> {
    let mut caps = autocad_m5_capabilities();
    let win_x64 = vec![PlatformConstraint::new(
        SupportedOs::Windows,
        SupportedArch::X86_64,
    )];
    let mut push_cap = |id: &str,
                        description: &str,
                        perm: PermissionScope,
                        requires_approval: bool,
                        supports_preview: bool,
                        idempotency: IdempotencyClassification,
                        retry: RetryClassification| {
        caps.push(CapabilityContract {
            id: id.to_string(),
            description: description.to_string(),
            required_permission: perm,
            requires_approval,
            supports_preview,
            input_schema_id: format!("cemp.{id}.in.v1"),
            output_schema_id: format!("cemp.{id}.out.v1"),
            idempotency,
            retry_policy: retry,
            platform_constraints: win_x64.clone(),
        });
    };

    push_cap(
        CAP_AUTOCAD_DRAWING_QUERY_ENTITIES,
        "Query AutoCAD drawing entities with pagination, bbox, layer, type, and handle filters.",
        PermissionScope::ReadOnly,
        false,
        false,
        IdempotencyClassification::IdempotentReadOnly,
        RetryClassification::SafeReadOnlyRetry,
    );
    push_cap(
        CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
        "Inspect layers, block definitions, cyclic nesting diagnostics, annotations, layouts, and xrefs.",
        PermissionScope::ReadOnly,
        false,
        false,
        IdempotencyClassification::IdempotentReadOnly,
        RetryClassification::SafeReadOnlyRetry,
    );
    push_cap(
        CAP_AUTOCAD_DRAWING_EDIT_PREVIEW,
        "Preview chunked AutoCAD drafting mutations and issue single-use HMAC-SHA256 preview token.",
        PermissionScope::MutationPreview,
        false,
        false,
        IdempotencyClassification::IdempotentMutation,
        RetryClassification::NeverRetryAutomatically,
    );
    push_cap(
        CAP_AUTOCAD_DRAWING_EDIT_APPLY,
        "Apply approved AutoCAD drafting mutations in transactional chunks with readback verification.",
        PermissionScope::MutationApply,
        true,
        true,
        IdempotencyClassification::NonIdempotentMutation,
        RetryClassification::ReconciliationRequiredBeforeRetry,
    );
    push_cap(
        CAP_AUTOCAD_DOCUMENT_PREVIEW,
        "Preview AutoCAD document/sheet lifecycle operations (open/save/save_as/layout/plot_pdf/purge/audit/xrefs).",
        PermissionScope::MutationPreview,
        false,
        false,
        IdempotencyClassification::IdempotentMutation,
        RetryClassification::NeverRetryAutomatically,
    );
    push_cap(
        CAP_AUTOCAD_DOCUMENT_APPLY,
        "Apply approved AutoCAD document/sheet lifecycle operations with backups and verification.",
        PermissionScope::MutationApply,
        true,
        true,
        IdempotencyClassification::NonIdempotentMutation,
        RetryClassification::ReconciliationRequiredBeforeRetry,
    );
    push_cap(
        CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE,
        "Read-only 2D intersection and OSNAP analysis for AutoCAD curves and entities.",
        PermissionScope::ReadOnly,
        false,
        false,
        IdempotencyClassification::IdempotentReadOnly,
        RetryClassification::SafeReadOnlyRetry,
    );
    push_cap(
        CAP_AUTOCAD_DRAWING_QA_AND_COMPARE,
        "Read-only 2D topology QA audit for micro-gaps, collinear overlaps, overshoots, and annotation collisions.",
        PermissionScope::ReadOnly,
        false,
        false,
        IdempotencyClassification::IdempotentReadOnly,
        RetryClassification::SafeReadOnlyRetry,
    );
    push_cap(
        CAP_AUTOCAD_LAYER_STYLE_PREVIEW,
        "Preview AutoCAD layer governance, layer states, linetypes, text styles, and dim/table/mleader style changes.",
        PermissionScope::MutationPreview,
        false,
        false,
        IdempotencyClassification::IdempotentMutation,
        RetryClassification::NeverRetryAutomatically,
    );
    push_cap(
        CAP_AUTOCAD_LAYER_STYLE_APPLY,
        "Apply approved AutoCAD layer and style governance operations with transactional readback verification.",
        PermissionScope::MutationApply,
        true,
        true,
        IdempotencyClassification::NonIdempotentMutation,
        RetryClassification::ReconciliationRequiredBeforeRetry,
    );
    push_cap(
        CAP_AUTOCAD_BLOCK_XREF_PREVIEW,
        "Preview AutoCAD block definition, rename/replace, attribute edit/ATTSYNC, WBLOCK export, and XREF operations.",
        PermissionScope::MutationPreview,
        false,
        false,
        IdempotencyClassification::IdempotentMutation,
        RetryClassification::NeverRetryAutomatically,
    );
    push_cap(
        CAP_AUTOCAD_BLOCK_XREF_APPLY,
        "Apply approved AutoCAD block, attribute, WBLOCK export, and XREF operations with readback verification.",
        PermissionScope::MutationApply,
        true,
        true,
        IdempotencyClassification::NonIdempotentMutation,
        RetryClassification::ReconciliationRequiredBeforeRetry,
    );
    push_cap(
        CAP_AUTOCAD_SELECT_AND_FILTER,
        "Read-only geometric window/polygon/fence selection, visual property filter, annotation filter, and deep text search.",
        PermissionScope::ReadOnly,
        false,
        false,
        IdempotencyClassification::IdempotentReadOnly,
        RetryClassification::SafeReadOnlyRetry,
    );
    push_cap(
        CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW,
        "Preview PaperSpace layout lifecycle, reorder/page setup, viewport creation/inspect/scale/lock, change_space, and multi-layout batch PDF plot.",
        PermissionScope::MutationPreview,
        false,
        false,
        IdempotencyClassification::IdempotentMutation,
        RetryClassification::NeverRetryAutomatically,
    );
    push_cap(
        CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY,
        "Apply approved PaperSpace layout, page setup, viewport, change_space, and multi-layout PDF plotting operations with readback and /MediaBox verification.",
        PermissionScope::MutationApply,
        true,
        true,
        IdempotencyClassification::NonIdempotentMutation,
        RetryClassification::ReconciliationRequiredBeforeRetry,
    );
    caps
}

/// Builds a validated `RegisteredWorkerSpec` for the `cemp-autocad` worker shim.
pub fn build_autocad_worker_spec(
    executable_path: impl Into<PathBuf>,
    working_directory: impl Into<PathBuf>,
) -> RegisteredWorkerSpec {
    RegisteredWorkerSpec {
        worker_id: AUTOCAD_WORKER_ID.to_string(),
        display_name: "CEMP AutoCAD .NET Worker Shim".to_string(),
        executable_path: executable_path.into(),
        fixed_args: Vec::new(),
        working_directory: working_directory.into(),
        runtime: WorkerRuntime::DotNet,
        target: ApplicationTarget::AutoCad { version_hint: None },
        supported_platforms: vec![PlatformConstraint::new(
            SupportedOs::Windows,
            SupportedArch::X86_64,
        )],
        allowed_capabilities: autocad_capabilities(),
        environment_policy: default_autocad_environment_policy(),
        startup_timeout_ms: DEFAULT_STARTUP_TIMEOUT_MS,
        graceful_shutdown_timeout_ms: DEFAULT_SHUTDOWN_TIMEOUT_MS,
        cancellation_grace_timeout_ms: DEFAULT_CANCELLATION_GRACE_MS,
        max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES,
        max_stderr_lines: DEFAULT_MAX_STDERR_LINES,
        concurrency_policy: WorkerConcurrencyPolicy::SingleFlight,
        restart_policy: WorkerRestartPolicy::Bounded {
            max_restarts: 3,
            initial_backoff_ms: 100,
            max_backoff_ms: 2_000,
        },
    }
}

/// Registers the `cemp-autocad` worker specification into the given `WorkerRegistry`.
pub fn register_autocad_worker(
    registry: &mut WorkerRegistry,
    executable_path: impl AsRef<Path>,
    working_directory: impl AsRef<Path>,
) -> Result<(), WorkerRegistryError> {
    let spec = build_autocad_worker_spec(
        executable_path.as_ref().to_path_buf(),
        working_directory.as_ref().to_path_buf(),
    );
    registry.register(spec)
}

/// Helper to locate the built `Cemp.AutoCad.Worker.exe` binary across debug/release and installed locations.
/// Prefers `CEMP_AUTOCAD_WORKER_EXE` override when set, otherwise picks the candidate with the newest modified timestamp.
pub fn locate_autocad_worker_exe() -> Option<PathBuf> {
    if let Some(path_str) = std::env::var_os("CEMP_AUTOCAD_WORKER_EXE") {
        let p = PathBuf::from(path_str);
        if p.is_file() {
            return Some(p);
        }
    }

    let mut candidates = Vec::new();
    if let Ok(cur) = std::env::current_exe() {
        let mut dir = cur.parent();
        while let Some(d) = dir {
            candidates.push(d.join("Cemp.AutoCad.Worker.exe"));
            candidates.push(d.join("autocad-worker").join("Cemp.AutoCad.Worker.exe"));
            candidates.push(
                d.join("workers")
                    .join("autocad-dotnet")
                    .join("Cemp.AutoCad.Worker.exe"),
            );
            candidates.push(
                d.join("workers")
                    .join("autocad-dotnet")
                    .join("src")
                    .join("Cemp.AutoCad.Worker")
                    .join("bin")
                    .join("Release")
                    .join("net10.0")
                    .join("Cemp.AutoCad.Worker.exe"),
            );
            dir = d.parent();
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(repo_root) = manifest_dir.parent().and_then(|p| p.parent()) {
        candidates.extend([
            repo_root.join(
                "workers/autocad-dotnet/src/Cemp.AutoCad.Worker/bin/Release/net10.0/Cemp.AutoCad.Worker.exe",
            ),
            repo_root.join("workers/autocad-dotnet/dist/worker/Cemp.AutoCad.Worker.exe"),
            repo_root.join("dist/worker/Cemp.AutoCad.Worker.exe"),
            repo_root.join(
                "workers/autocad-dotnet/src/Cemp.AutoCad.Worker/bin/Debug/net10.0/Cemp.AutoCad.Worker.exe",
            ),
        ]);
    }
    candidates.extend([
        PathBuf::from(
            "workers/autocad-dotnet/src/Cemp.AutoCad.Worker/bin/Release/net10.0/Cemp.AutoCad.Worker.exe",
        ),
        PathBuf::from("workers/autocad-dotnet/dist/worker/Cemp.AutoCad.Worker.exe"),
        PathBuf::from("dist/worker/Cemp.AutoCad.Worker.exe"),
        PathBuf::from(
            "workers/autocad-dotnet/src/Cemp.AutoCad.Worker/bin/Debug/net10.0/Cemp.AutoCad.Worker.exe",
        ),
        PathBuf::from("Cemp.AutoCad.Worker.exe"),
    ]);

    candidates
        .into_iter()
        .filter(|c| c.is_file())
        .max_by_key(|c| std::fs::metadata(c).and_then(|m| m.modified()).ok())
}
