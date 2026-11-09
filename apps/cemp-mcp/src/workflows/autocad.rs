//! AutoCAD Drawing Inspection & Ingestion Workflow (M5.3).
//!
//! Provides typed, bounded, read-only inspection of AutoCAD drawings,
//! unit resolution and conversion to canonical SI meters (`cemp-units`),
//! geometric mapping to `cemp-geometry` primitives with `EntityMetadata`,
//! strict count reconciliation validation, and a DXF comparison feasibility harness.

use crate::workers::audit::WorkerAuditLog;
use crate::workers::autocad::{
    locate_autocad_worker_exe, AutoCadDocumentSummary, AutoCadLayerSummary,
    DiscoveredInstanceSummary, DocumentListRequest, DocumentListResponse, DrawingInspectRequest,
    DrawingInspectResponse, InspectionEntityCounts, InstanceListRequest, InstanceListResponse,
    RawAutoCadEntityDto, UnsupportedEntityDiagnosticDto, AUTOCAD_WORKER_ID,
    CAP_AUTOCAD_DOCUMENT_LIST, CAP_AUTOCAD_DRAWING_INSPECT, CAP_AUTOCAD_INSTANCE_LIST,
};
use crate::workers::registry::WorkerRegistry;
use crate::workers::runtime::{WorkerExecutionRequest, WorkerRuntime};
use cemp_adapter_api::{
    OperationContext, OperationState, PermissionContext, PermissionScope, WorkerHealthStatus,
};
use cemp_dxf::{DxfDrawingUnits, DxfImportOptions, DxfReader, ImportPolicy};
use cemp_geometry::{
    Arc2, BoundingBox2, Circle2, EntityMetadata, GeometricTolerance, GeometryEntity, GeometryModel,
    GeometryPrimitive, LineSegment2, Point2, Polyline2, PolylineVertex2,
};
use cemp_units::LengthMeter;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;
use thiserror::Error;

/// Typed workflow errors for AutoCAD operations.
#[derive(Debug, Error)]
pub enum AutocadWorkflowError {
    #[error("AutoCAD worker requires Windows/x86_64 host platform: {0}")]
    UnsupportedPlatform(String),

    #[error("AutoCAD worker executable was not found. Please build Cemp.AutoCad.Worker first.")]
    WorkerExecutableNotFound,

    #[error("AutoCAD worker runtime error: {0}")]
    WorkerRuntime(String),

    #[error("AutoCAD operation '{0}' failed: {1}")]
    OperationFailed(String, String),

    #[error("Drawing units are unitless (INSUNITS = 0), but no unit_override was specified.")]
    UnitlessWithoutOverride,

    #[error("Unsupported AutoCAD drawing units code INSUNITS={0}.")]
    UnsupportedDrawingUnits(i32),

    #[error("Unknown unit override '{0}'. Supported: 'Meters', 'Millimeters', 'Centimeters', 'Inches', 'Feet'.")]
    UnknownUnitOverride(String),

    #[error("Entity counts failed reconciliation: total={total}, but supported ({supported}) + unsupported ({unsupported}) + skipped ({skipped}) = {expected}.")]
    CountReconciliationMismatch {
        total: i32,
        supported: i32,
        unsupported: i32,
        skipped: i32,
        expected: i32,
    },

    #[error("Geometry conversion error for entity handle '{handle}': {reason}")]
    GeometryConversion { handle: String, reason: String },

    #[error("Serialization or parsing error: {0}")]
    Serialization(String),

    #[error("DXF import error: {0}")]
    DxfImport(String),
}

/// Resolves AutoCAD `INSUNITS` code and optional caller override to a strongly typed `DxfDrawingUnits`
/// and the scale factor to multiply raw CAD numbers by to produce canonical SI meters.
pub fn resolve_autocad_units(
    insunits_code: i32,
    unit_override: Option<&str>,
) -> Result<(DxfDrawingUnits, f64), AutocadWorkflowError> {
    if insunits_code == 0 {
        match unit_override {
            Some(override_str) => parse_unit_override(override_str),
            None => Err(AutocadWorkflowError::UnitlessWithoutOverride),
        }
    } else {
        match insunits_code {
            1 => Ok((DxfDrawingUnits::Inches, 0.0254)),
            2 => Ok((DxfDrawingUnits::Feet, 0.3048)),
            4 => Ok((DxfDrawingUnits::Millimeters, 0.001)),
            5 => Ok((DxfDrawingUnits::Centimeters, 0.01)),
            6 => Ok((DxfDrawingUnits::Meters, 1.0)),
            other => Err(AutocadWorkflowError::UnsupportedDrawingUnits(other)),
        }
    }
}

fn parse_unit_override(override_str: &str) -> Result<(DxfDrawingUnits, f64), AutocadWorkflowError> {
    let lower = override_str.trim().to_lowercase();
    match lower.as_str() {
        "m" | "meter" | "meters" => Ok((DxfDrawingUnits::Meters, 1.0)),
        "mm" | "millimeter" | "millimeters" => Ok((DxfDrawingUnits::Millimeters, 0.001)),
        "cm" | "centimeter" | "centimeters" => Ok((DxfDrawingUnits::Centimeters, 0.01)),
        "in" | "inch" | "inches" => Ok((DxfDrawingUnits::Inches, 0.0254)),
        "ft" | "foot" | "feet" => Ok((DxfDrawingUnits::Feet, 0.3048)),
        _ => Err(AutocadWorkflowError::UnknownUnitOverride(
            override_str.to_string(),
        )),
    }
}

/// Converts a raw `DrawingInspectResponse` from the AutoCAD .NET plugin into a typed CEMP `GeometryModel`.
///
/// Invariants:
/// - Entity counts must strictly reconcile: `total == supported + unsupported + skipped`.
/// - Raw CAD coordinates are multiplied by the unit scale factor to yield canonical SI meters.
/// - Supported primitives (`LINE`, `CIRCLE`, `ARC`, `LWPOLYLINE`) are validated against `cemp-geometry` invariants.
/// - Each geometry entity is tagged with `EntityMetadata` containing layer, source handle, color, and source type.
pub fn convert_raw_inspection_to_cemp(
    raw: &DrawingInspectResponse,
    unit_override: Option<&str>,
) -> Result<GeometryModel, AutocadWorkflowError> {
    if !raw.counts.reconciles() {
        return Err(AutocadWorkflowError::CountReconciliationMismatch {
            total: raw.counts.total_entities,
            supported: raw.counts.supported_entities,
            unsupported: raw.counts.unsupported_entities,
            skipped: raw.counts.skipped_entities,
            expected: raw.counts.supported_entities
                + raw.counts.unsupported_entities
                + raw.counts.skipped_entities,
        });
    }

    let (_units, scale) = resolve_autocad_units(raw.insunits_code, unit_override)?;
    let mut model = GeometryModel::new();

    for raw_ent in &raw.entities {
        let handle = &raw_ent.handle;
        let layer = if raw_ent.layer.is_empty() {
            "0".to_string()
        } else {
            raw_ent.layer.clone()
        };

        let mut meta = EntityMetadata::new(layer);
        meta.handle = Some(handle.clone());
        meta.color = raw_ent.color_index;
        meta.source_type = Some(raw_ent.entity_type.clone());

        let primitive = match raw_ent.entity_type.to_uppercase().as_str() {
            "LINE" => {
                let line_dto = raw_ent.line.as_ref().ok_or_else(|| {
                    AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: "Missing LINE entity payload".to_string(),
                    }
                })?;
                if line_dto.start.len() < 2 || line_dto.end.len() < 2 {
                    return Err(AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: "LINE coordinates must have at least X and Y".to_string(),
                    });
                }
                let start =
                    Point2::from_xy_meters(line_dto.start[0] * scale, line_dto.start[1] * scale)
                        .map_err(|e| AutocadWorkflowError::GeometryConversion {
                            handle: handle.clone(),
                            reason: e.to_string(),
                        })?;
                let end = Point2::from_xy_meters(line_dto.end[0] * scale, line_dto.end[1] * scale)
                    .map_err(|e| AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: e.to_string(),
                    })?;
                let line_seg = LineSegment2::new(start, end).map_err(|e| {
                    AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: e.to_string(),
                    }
                })?;
                GeometryPrimitive::Line(line_seg)
            }
            "CIRCLE" => {
                let circle_dto = raw_ent.circle.as_ref().ok_or_else(|| {
                    AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: "Missing CIRCLE entity payload".to_string(),
                    }
                })?;
                if circle_dto.center.len() < 2 {
                    return Err(AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: "CIRCLE center must have at least X and Y".to_string(),
                    });
                }
                let center = Point2::from_xy_meters(
                    circle_dto.center[0] * scale,
                    circle_dto.center[1] * scale,
                )
                .map_err(|e| AutocadWorkflowError::GeometryConversion {
                    handle: handle.clone(),
                    reason: e.to_string(),
                })?;
                let radius = LengthMeter::new(circle_dto.radius * scale);
                let circle = Circle2::new(center, radius).map_err(|e| {
                    AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: e.to_string(),
                    }
                })?;
                GeometryPrimitive::Circle(circle)
            }
            "ARC" => {
                let arc_dto = raw_ent.arc.as_ref().ok_or_else(|| {
                    AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: "Missing ARC entity payload".to_string(),
                    }
                })?;
                if arc_dto.center.len() < 2 {
                    return Err(AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: "ARC center must have at least X and Y".to_string(),
                    });
                }
                let center =
                    Point2::from_xy_meters(arc_dto.center[0] * scale, arc_dto.center[1] * scale)
                        .map_err(|e| AutocadWorkflowError::GeometryConversion {
                            handle: handle.clone(),
                            reason: e.to_string(),
                        })?;
                let radius = LengthMeter::new(arc_dto.radius * scale);
                let arc = Arc2::new(
                    center,
                    radius,
                    arc_dto.start_angle_rad,
                    arc_dto.end_angle_rad,
                )
                .map_err(|e| AutocadWorkflowError::GeometryConversion {
                    handle: handle.clone(),
                    reason: e.to_string(),
                })?;
                GeometryPrimitive::Arc(arc)
            }
            "LWPOLYLINE" | "POLYLINE" => {
                let pline_dto = raw_ent.polyline.as_ref().ok_or_else(|| {
                    AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: "Missing POLYLINE entity payload".to_string(),
                    }
                })?;
                let mut vertices = Vec::with_capacity(pline_dto.vertices.len());
                for v in &pline_dto.vertices {
                    let pt = Point2::from_xy_meters(v.x * scale, v.y * scale).map_err(|e| {
                        AutocadWorkflowError::GeometryConversion {
                            handle: handle.clone(),
                            reason: e.to_string(),
                        }
                    })?;
                    let vert = PolylineVertex2::new(pt, v.bulge).map_err(|e| {
                        AutocadWorkflowError::GeometryConversion {
                            handle: handle.clone(),
                            reason: e.to_string(),
                        }
                    })?;
                    vertices.push(vert);
                }
                let pline = Polyline2::new(vertices, pline_dto.is_closed).map_err(|e| {
                    AutocadWorkflowError::GeometryConversion {
                        handle: handle.clone(),
                        reason: e.to_string(),
                    }
                })?;
                GeometryPrimitive::Polyline(pline)
            }
            other => {
                return Err(AutocadWorkflowError::GeometryConversion {
                    handle: handle.clone(),
                    reason: format!("Unexpected entity type '{other}' marked as supported"),
                });
            }
        };

        model.add_entity(GeometryEntity::new(primitive, meta));
    }

    Ok(model)
}

// -----------------------------------------------------------------------------
// High-Level MCP Status & Inspection Workflows
// -----------------------------------------------------------------------------

/// Summary of AutoCAD integration status returned by `cemp_autocad_status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AutocadStatusReport {
    pub worker_id: String,
    pub worker_health: String,
    pub worker_health_message: Option<String>,
    pub instances: Vec<DiscoveredInstanceSummary>,
    pub active_instance_id: Option<String>,
    pub documents: Vec<AutoCadDocumentSummary>,
    pub skipped_records: Vec<String>,
}

/// Parameters for `cemp_autocad_status`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AutocadStatusParams {
    /// Optional specific AutoCAD instance ID to inspect. If omitted, discovered instances are listed.
    pub instance_id: Option<String>,
}

/// Bounding box representation in canonical SI meters for inspection reports.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InspectionBoundingBoxDto {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl From<BoundingBox2> for InspectionBoundingBoxDto {
    fn from(bb: BoundingBox2) -> Self {
        Self {
            min_x: bb.min.x.value(),
            min_y: bb.min.y.value(),
            max_x: bb.max.x.value(),
            max_y: bb.max.y.value(),
        }
    }
}

/// Comprehensive inspection report returned by `cemp_autocad_drawing_inspect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AutocadInspectionReport {
    pub product_name: String,
    pub product_version: String,
    pub instance_id: String,
    pub document_id: String,
    pub document_name: String,
    pub document_path: Option<String>,
    pub is_active: bool,
    pub is_read_only: bool,
    pub insunits_code: i32,
    pub insunits_name: String,
    pub effective_unit: String,
    pub scale_to_meters: f64,
    pub coordinate_system: String,
    pub dbmod: i32,
    pub edit_counter: i64,
    pub drawing_state_digest: String,
    pub layers: Vec<AutoCadLayerSummary>,
    pub counts: InspectionEntityCounts,
    pub supported_entities: Vec<RawAutoCadEntityDto>,
    pub unsupported_entities: Vec<UnsupportedEntityDiagnosticDto>,
    pub converted_model_entity_count: usize,
    pub bounding_box: Option<InspectionBoundingBoxDto>,
    pub has_more: bool,
    pub continuation_token: Option<String>,
}

/// Parameters for `cemp_autocad_drawing_inspect`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AutocadDrawingInspectParams {
    /// Optional target AutoCAD instance ID. If omitted, target is selected automatically.
    pub instance_id: Option<String>,
    /// Optional target open document ID. If omitted, active document is inspected.
    pub document_id: Option<String>,
    /// Number of entities to return per page (default: 500, max: 2000).
    pub page_size: Option<i32>,
    /// Continuation token returned by previous inspection page.
    pub continuation_token: Option<String>,
    /// Hard cap on maximum entities examined in this request (default: 10000).
    pub entity_cap: Option<i32>,
    /// Explicit unit override if drawing is Unitless (e.g. 'Millimeters', 'Meters').
    pub unit_override: Option<String>,
}

/// Orchestrates the `cemp_autocad_status` workflow asynchronously.
pub async fn get_autocad_status_workflow(
    workspace: &Path,
    params: &AutocadStatusParams,
) -> Result<AutocadStatusReport, AutocadWorkflowError> {
    if !cfg!(windows) {
        return Ok(AutocadStatusReport {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            worker_health: "UnsupportedPlatform".to_string(),
            worker_health_message: Some(
                "AutoCAD worker requires Windows/x86_64 host platform.".to_string(),
            ),
            instances: Vec::new(),
            active_instance_id: None,
            documents: Vec::new(),
            skipped_records: Vec::new(),
        });
    }

    let worker_exe =
        locate_autocad_worker_exe().ok_or(AutocadWorkflowError::WorkerExecutableNotFound)?;

    let mut runtime = create_autocad_worker_runtime(workspace, &worker_exe)?;
    runtime
        .start_worker(AUTOCAD_WORKER_ID)
        .await
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(format!("Failed to start worker: {e}")))?;

    let health = runtime
        .check_worker_health(AUTOCAD_WORKER_ID, false)
        .await
        .unwrap_or_else(|_| WorkerHealthStatus::Degraded {
            reason: "Health query failed".into(),
        });

    let (health_str, health_msg) = match &health {
        WorkerHealthStatus::Healthy { detail } => ("Healthy", detail.clone()),
        WorkerHealthStatus::Degraded { reason } => ("Degraded", Some(reason.clone())),
        WorkerHealthStatus::Unavailable { reason } => ("Unavailable", Some(reason.clone())),
    };

    // 1. List instances
    let inst_req = InstanceListRequest {
        include_unreachable: true,
    };
    let inst_outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            operation_id: format!("op-inst-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_AUTOCAD_INSTANCE_LIST.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 5000,
            payload: serde_json::to_value(&inst_req)
                .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?,
        })
        .await
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

    let (instances, skipped) = if inst_outcome.state == OperationState::Succeeded {
        let resp: InstanceListResponse =
            serde_json::from_value(inst_outcome.data.unwrap_or_default())
                .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?;
        (
            resp.instances,
            resp.skipped_records
                .into_iter()
                .map(|s| format!("{}: {}", s.reason_code, s.message))
                .collect(),
        )
    } else {
        (Vec::new(), Vec::new())
    };

    // 2. If instance specified or available, list documents
    let target_instance_id = params.instance_id.clone().or_else(|| {
        instances
            .iter()
            .find(|i| i.bridge_reachable)
            .map(|i| i.instance_id.clone())
    });

    let mut documents = Vec::new();
    if let Some(target_id) = &target_instance_id {
        let doc_req = DocumentListRequest {
            instance_id: Some(target_id.clone()),
        };
        let doc_outcome = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.to_string(),
                operation_id: format!("op-doc-{}", uuid::Uuid::new_v4()),
                capability_id: CAP_AUTOCAD_DOCUMENT_LIST.to_string(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::ReadOnly,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 5000,
                payload: serde_json::to_value(&doc_req)
                    .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?,
            })
            .await
            .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

        if doc_outcome.state == OperationState::Succeeded {
            if let Some(data) = doc_outcome.data {
                if let Ok(doc_resp) = serde_json::from_value::<DocumentListResponse>(data) {
                    documents = doc_resp.documents;
                }
            }
        }
    }

    let _ = runtime
        .stop_worker(AUTOCAD_WORKER_ID, "normal workflow completion")
        .await;

    Ok(AutocadStatusReport {
        worker_id: AUTOCAD_WORKER_ID.to_string(),
        worker_health: health_str.to_string(),
        worker_health_message: health_msg,
        instances,
        active_instance_id: target_instance_id,
        documents,
        skipped_records: skipped,
    })
}

/// Orchestrates the `cemp_autocad_drawing_inspect` workflow asynchronously.
pub async fn inspect_drawing_workflow(
    workspace: &Path,
    params: &AutocadDrawingInspectParams,
) -> Result<AutocadInspectionReport, AutocadWorkflowError> {
    if !cfg!(windows) {
        return Err(AutocadWorkflowError::UnsupportedPlatform(
            "AutoCAD drawing inspection requires Windows/x86_64 host platform.".to_string(),
        ));
    }

    let worker_exe =
        locate_autocad_worker_exe().ok_or(AutocadWorkflowError::WorkerExecutableNotFound)?;

    let mut runtime = create_autocad_worker_runtime(workspace, &worker_exe)?;
    runtime
        .start_worker(AUTOCAD_WORKER_ID)
        .await
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(format!("Failed to start worker: {e}")))?;

    let inspect_req = DrawingInspectRequest {
        instance_id: params.instance_id.clone(),
        document_id: params.document_id.clone(),
        page_size: params.page_size,
        continuation_token: params.continuation_token.clone(),
        entity_cap: params.entity_cap,
        unit_override: params.unit_override.clone(),
    };

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            operation_id: format!("op-insp-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_AUTOCAD_DRAWING_INSPECT.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::ReadOnly,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 15_000,
            payload: serde_json::to_value(&inspect_req)
                .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?,
        })
        .await
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

    let _ = runtime
        .stop_worker(AUTOCAD_WORKER_ID, "normal inspection completion")
        .await;

    if outcome.state != OperationState::Succeeded {
        let msg = outcome
            .error
            .map(|err| format!("{}: {}", err.code, err.message))
            .unwrap_or_else(|| "Inspection operation failed in worker host.".to_string());
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_INSPECT.to_string(),
            msg,
        ));
    }

    let raw_resp: DrawingInspectResponse =
        serde_json::from_value(outcome.data.ok_or_else(|| {
            AutocadWorkflowError::Serialization("Missing data in inspect response".into())
        })?)
        .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?;

    let (effective_units, scale) =
        resolve_autocad_units(raw_resp.insunits_code, params.unit_override.as_deref())?;

    let geom_model = convert_raw_inspection_to_cemp(&raw_resp, params.unit_override.as_deref())?;
    let bbox = geom_model.bounding_box();

    Ok(AutocadInspectionReport {
        product_name: raw_resp.product_name,
        product_version: raw_resp.product_version,
        instance_id: raw_resp.instance_id,
        document_id: raw_resp.document_id,
        document_name: raw_resp.document_name,
        document_path: raw_resp.document_path,
        is_active: raw_resp.is_active,
        is_read_only: raw_resp.is_read_only,
        insunits_code: raw_resp.insunits_code,
        insunits_name: raw_resp.insunits_name,
        effective_unit: format!("{:?}", effective_units),
        scale_to_meters: scale,
        coordinate_system: raw_resp.coordinate_system,
        dbmod: raw_resp.dbmod,
        edit_counter: raw_resp.edit_counter,
        drawing_state_digest: raw_resp.drawing_state_digest,
        layers: raw_resp.layers,
        counts: raw_resp.counts,
        supported_entities: raw_resp.entities,
        unsupported_entities: raw_resp.unsupported_entities,
        converted_model_entity_count: geom_model.entities().len(),
        bounding_box: bbox.map(Into::into),
        has_more: raw_resp.has_more,
        continuation_token: raw_resp.continuation_token,
    })
}

fn create_autocad_worker_runtime(
    workspace: &Path,
    worker_exe: &Path,
) -> Result<WorkerRuntime, AutocadWorkflowError> {
    let mut trusted_roots = Vec::new();
    if let Some(parent) = worker_exe.parent() {
        trusted_roots.push(parent.to_path_buf());
    }
    trusted_roots.push(workspace.to_path_buf());

    let working_roots = vec![workspace.to_path_buf()];

    let mut registry = WorkerRegistry::new(trusted_roots, working_roots, WorkerAuditLog::new(64))
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

    crate::workers::autocad::register_autocad_worker(&mut registry, worker_exe, workspace)
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

    Ok(WorkerRuntime::new(registry, Some(workspace.to_path_buf())))
}

// -----------------------------------------------------------------------------
// Native AutoCAD vs Headless DXF Comparison Feasibility Harness
// -----------------------------------------------------------------------------

/// Detailed comparison report between native AutoCAD inspection model and headless DXF import.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NativeDxfComparisonReport {
    pub matched: bool,
    pub total_native_entities: usize,
    pub total_dxf_entities: usize,
    pub native_counts_by_type: BTreeMap<String, usize>,
    pub dxf_counts_by_type: BTreeMap<String, usize>,
    pub max_linear_deviation_m: f64,
    pub bounding_box_matched: bool,
    pub diagnostics: Vec<String>,
}

/// Compares a native AutoCAD `GeometryModel` with a headless DXF import of the same drawing within tolerance.
pub fn compare_native_inspection_with_dxf(
    native_model: &GeometryModel,
    dxf_bytes: &[u8],
    unit_override: Option<DxfDrawingUnits>,
    tolerance: &GeometricTolerance,
) -> Result<NativeDxfComparisonReport, AutocadWorkflowError> {
    let import_options = DxfImportOptions {
        policy: ImportPolicy::Strict,
        unit_override,
        tolerance: *tolerance,
    };

    let mut cursor = Cursor::new(dxf_bytes);
    let dxf_result = DxfReader::read_from_reader(&mut cursor, &import_options)
        .map_err(|e| AutocadWorkflowError::DxfImport(e.to_string()))?;

    let dxf_model = dxf_result.model;
    let mut diagnostics = Vec::new();
    let mut max_deviation = 0.0f64;

    let mut native_counts = BTreeMap::new();
    for ent in native_model.entities() {
        let t = ent.primitive.type_name().to_string();
        *native_counts.entry(t).or_insert(0) += 1;
    }

    let mut dxf_counts = BTreeMap::new();
    for ent in dxf_model.entities() {
        let t = ent.primitive.type_name().to_string();
        *dxf_counts.entry(t).or_insert(0) += 1;
    }

    let count_matched = native_model.entities().len() == dxf_model.entities().len();
    if !count_matched {
        diagnostics.push(format!(
            "Total entity count mismatch: native={}, dxf={}",
            native_model.entities().len(),
            dxf_model.entities().len()
        ));
    }

    // Compare bounding boxes
    let native_bbox = native_model.bounding_box();
    let dxf_bbox = dxf_model.bounding_box();
    let bbox_matched = match (native_bbox, dxf_bbox) {
        (Some(nb), Some(db)) => {
            let dx_min = (nb.min.x.value() - db.min.x.value()).abs();
            let dy_min = (nb.min.y.value() - db.min.y.value()).abs();
            let dx_max = (nb.max.x.value() - db.max.x.value()).abs();
            let dy_max = (nb.max.y.value() - db.max.y.value()).abs();

            max_deviation = max_deviation
                .max(dx_min)
                .max(dy_min)
                .max(dx_max)
                .max(dy_max);
            let linear_tol = tolerance.linear.value();
            dx_min <= linear_tol
                && dy_min <= linear_tol
                && dx_max <= linear_tol
                && dy_max <= linear_tol
        }
        (None, None) => true,
        _ => {
            diagnostics.push("One model had an empty bounding box while the other did not.".into());
            false
        }
    };

    if !bbox_matched {
        diagnostics.push(format!(
            "Bounding boxes did not match within linear tolerance (max deviation: {max_deviation:.6} m)"
        ));
    }

    let matched = count_matched && bbox_matched && native_counts == dxf_counts;

    Ok(NativeDxfComparisonReport {
        matched,
        total_native_entities: native_model.entities().len(),
        total_dxf_entities: dxf_model.entities().len(),
        native_counts_by_type: native_counts,
        dxf_counts_by_type: dxf_counts,
        max_linear_deviation_m: max_deviation,
        bounding_box_matched: bbox_matched,
        diagnostics,
    })
}
