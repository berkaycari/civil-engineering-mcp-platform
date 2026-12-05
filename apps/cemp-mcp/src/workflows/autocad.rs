//! AutoCAD Drawing Inspection & Ingestion Workflow (M5.3).
//!
//! Provides typed, bounded, read-only inspection of AutoCAD drawings,
//! unit resolution and conversion to canonical SI meters (`cemp-units`),
//! geometric mapping to `cemp-geometry` primitives with `EntityMetadata`,
//! strict count reconciliation validation, and a DXF comparison feasibility harness.

use crate::workers::audit::{WorkerAuditLog, DEFAULT_MAX_AUDIT_EVENTS};
use crate::workers::autocad::{
    locate_autocad_worker_exe, AutoCadDocumentSummary, AutoCadLayerSummary,
    DiscoveredInstanceSummary, DocumentListRequest, DocumentListResponse, DrawingApplyRequest,
    DrawingInspectRequest, DrawingInspectResponse, DrawingPreviewRequest, ExportDxfCopyRequest,
    ExportDxfCopyResponse, InspectionEntityCounts, InstanceListRequest, InstanceListResponse,
    RawAutoCadEntityDto, UnsupportedEntityDiagnosticDto, AUTOCAD_WORKER_ID,
    CAP_AUTOCAD_DOCUMENT_LIST, CAP_AUTOCAD_DRAWING_APPLY_CHANGE,
    CAP_AUTOCAD_DRAWING_EXPORT_DXF_COPY, CAP_AUTOCAD_DRAWING_INSPECT,
    CAP_AUTOCAD_DRAWING_PREVIEW_CHANGE, CAP_AUTOCAD_INSTANCE_LIST,
};
pub use crate::workers::autocad::{
    DrawingApplyResponse, DrawingMutationBatchDto, DrawingPreviewResponse,
};
use crate::workers::registry::WorkerRegistry;
use crate::workers::runtime::{
    acquire_scoped_runtime, PersistentWorkerSlot, ScopedWorkerRuntime, WorkerExecutionRequest,
    WorkerRuntime,
};
use cemp_adapter_api::{
    OperationContext, OperationState, PermissionContext, PermissionScope, WorkerHealthStatus,
};
use cemp_dxf::{DxfDrawingUnits, DxfImportOptions, DxfReader, ImportPolicy};
use cemp_geometry::{
    Arc2, BoundingBox2, Circle2, EntityMetadata, GeometricTolerance, GeometryEntity, GeometryModel,
    GeometryPrimitive, LineSegment2, Point2, Polyline2, PolylineVertex2,
};
use cemp_project::manifest::{ArtifactManifest, ArtifactType};
use cemp_units::LengthMeter;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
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

    #[error("Approval required: {0}")]
    ApprovalRequired(String),

    #[error("Preview token invalid or missing: {0}")]
    InvalidPreviewToken(String),

    #[error("Mutation validation error: {0}")]
    MutationValidation(String),

    #[error("Export verification failed: {0}")]
    ExportVerification(String),

    #[error("Operation state was uncertain and requires reconciliation: {0}")]
    UncertainState(String),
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

/// Diagnostic entry for a single preflight check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PreflightDiagnosticEntry {
    pub check: String,
    pub passed: bool,
    pub code: String,
    pub message: String,
    pub details: Option<String>,
}

/// Structured preflight diagnostic report for AutoCAD host environment and CEMP integration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AutocadPreflightDiagnostics {
    pub host_os: String,
    pub host_arch: String,
    pub is_windows: bool,
    pub dotnet_runtime_detected: bool,
    pub dotnet_version: Option<String>,
    pub autocad_installed: bool,
    pub autocad_executable_path: Option<String>,
    pub autocad_version_hint: Option<String>,
    pub worker_binary_found: bool,
    pub worker_binary_path: Option<String>,
    pub discovery_directory_exists: bool,
    pub discovery_directory_path: Option<String>,
    pub ipc_protocol_version: u32,
    #[serde(default)]
    pub supported_autocad_releases: Vec<String>,
    #[serde(default)]
    pub plugin_bundle_version: String,
    pub checks: Vec<PreflightDiagnosticEntry>,
    pub all_checks_passed: bool,
}

fn detect_dotnet_runtime() -> (bool, Option<String>) {
    if let Ok(root) = std::env::var("DOTNET_ROOT") {
        let root_path = PathBuf::from(&root);
        let shared = root_path.join("shared/Microsoft.NETCore.App");
        if shared.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&shared) {
                let versions: Vec<String> = entries
                    .filter_map(|e| e.ok())
                    .filter(|e| e.path().is_dir())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect();
                if !versions.is_empty() {
                    return (true, Some(versions.join(", ")));
                }
            }
            return (true, Some(root));
        }
    }

    if cfg!(windows) {
        let std_shared = PathBuf::from(r"C:\Program Files\dotnet\shared\Microsoft.NETCore.App");
        if std_shared.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&std_shared) {
                let versions: Vec<String> = entries
                    .filter_map(|e| e.ok())
                    .filter(|e| e.path().is_dir())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect();
                if !versions.is_empty() {
                    return (true, Some(versions.join(", ")));
                }
            }
            return (
                true,
                Some("Standard .NET installation detected".to_string()),
            );
        }
    }

    let mut dotnet_cmd = std::process::Command::new("dotnet");
    dotnet_cmd.arg("--version");
    cemp_adapter_api::prepare_std_command(&mut dotnet_cmd);
    if let Ok(out) = dotnet_cmd.output() {
        if out.status.success() {
            let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return (true, Some(ver));
        }
    }

    (false, None)
}

fn detect_autocad_installation() -> (bool, Option<String>, Option<String>) {
    let (installed, exe, details) =
        crate::tools::detect_autocad_executable_windows(&crate::tools::SystemEnvironment);
    (
        installed,
        exe.map(|p| p.to_string_lossy().to_string()),
        details,
    )
}

fn detect_discovery_directory() -> (bool, Option<String>) {
    if let Ok(env_dir) = std::env::var("CEMP_AUTOCAD_INSTANCE_DIR") {
        let p = PathBuf::from(&env_dir);
        let exists = p.is_dir();
        return (exists, Some(env_dir));
    }

    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local_app_data).join(r"cemp\autocad\instances");
        let exists = p.is_dir();
        return (exists, Some(p.to_string_lossy().to_string()));
    }

    (false, None)
}

/// Inspects host environment for AutoCAD compatibility without executing child processes or mutations.
pub fn run_autocad_preflight_diagnostics() -> AutocadPreflightDiagnostics {
    let host_os = std::env::consts::OS.to_string();
    let host_arch = std::env::consts::ARCH.to_string();
    let is_windows = cfg!(windows);

    let mut checks = Vec::new();

    // 1. Host OS and Architecture
    let os_arch_ok = is_windows && (host_arch == "x86_64" || host_arch == "x86");
    checks.push(PreflightDiagnosticEntry {
        check: "HOST_OS_ARCH".to_string(),
        passed: os_arch_ok,
        code: if os_arch_ok {
            "OS_ARCH_COMPATIBLE".to_string()
        } else {
            "ERR_UNSUPPORTED_PLATFORM".to_string()
        },
        message: if os_arch_ok {
            format!("Host OS ({host_os}) and architecture ({host_arch}) are supported.")
        } else {
            format!("Host OS ({host_os}) and architecture ({host_arch}) are unsupported. AutoCAD worker requires Windows x86_64.")
        },
        details: Some(format!("OS: {host_os}, Arch: {host_arch}")),
    });

    // 2. .NET Runtime Detection
    let (dotnet_detected, dotnet_version) = detect_dotnet_runtime();
    checks.push(PreflightDiagnosticEntry {
        check: "DOTNET_RUNTIME".to_string(),
        passed: dotnet_detected,
        code: if dotnet_detected {
            "DOTNET_RUNTIME_DETECTED".to_string()
        } else {
            "ERR_DOTNET_MISSING".to_string()
        },
        message: if dotnet_detected {
            format!(
                ".NET runtime detected: {}",
                dotnet_version.as_deref().unwrap_or("active")
            )
        } else {
            ".NET runtime (.NET 10.0 or 8.0) was not detected on this host.".to_string()
        },
        details: dotnet_version.clone(),
    });

    // 3. AutoCAD Host Application Discovery
    let (acad_installed, acad_path, acad_version_hint) = detect_autocad_installation();
    checks.push(PreflightDiagnosticEntry {
        check: "AUTOCAD_HOST".to_string(),
        passed: acad_installed,
        code: if acad_installed {
            "AUTOCAD_HOST_DISCOVERED".to_string()
        } else {
            "ERR_AUTOCAD_NOT_INSTALLED".to_string()
        },
        message: if acad_installed {
            format!(
                "AutoCAD host discovered: {}",
                acad_version_hint.as_deref().unwrap_or("AutoCAD")
            )
        } else {
            "AutoCAD host application (acad.exe / accoreconsole.exe) was not found in standard paths.".to_string()
        },
        details: acad_path.clone(),
    });

    // 4. CEMP AutoCAD Worker Executable
    let worker_opt = locate_autocad_worker_exe();
    let worker_found = worker_opt.is_some();
    let worker_path = worker_opt.map(|p| p.to_string_lossy().to_string());
    checks.push(PreflightDiagnosticEntry {
        check: "WORKER_BINARY".to_string(),
        passed: worker_found,
        code: if worker_found {
            "WORKER_BINARY_FOUND".to_string()
        } else {
            "ERR_WORKER_BINARY_NOT_FOUND".to_string()
        },
        message: if worker_found {
            "CEMP AutoCAD worker executable located successfully.".to_string()
        } else {
            "CEMP AutoCAD worker executable not found. Build Cemp.AutoCad.Worker or publish package first.".to_string()
        },
        details: worker_path.clone(),
    });

    // 5. Active Discovery Directory Status
    let (disc_exists, disc_path) = detect_discovery_directory();
    checks.push(PreflightDiagnosticEntry {
        check: "DISCOVERY_DIRECTORY".to_string(),
        passed: true,
        code: if disc_exists {
            "DISCOVERY_DIR_EXISTS".to_string()
        } else {
            "DISCOVERY_DIR_ABSENT".to_string()
        },
        message: if disc_exists {
            "AutoCAD instance discovery directory exists.".to_string()
        } else {
            "AutoCAD instance discovery directory does not exist yet (created when plugin loads)."
                .to_string()
        },
        details: disc_path.clone(),
    });

    let all_checks_passed = os_arch_ok && dotnet_detected && worker_found;

    AutocadPreflightDiagnostics {
        host_os,
        host_arch,
        is_windows,
        dotnet_runtime_detected: dotnet_detected,
        dotnet_version,
        autocad_installed: acad_installed,
        autocad_executable_path: acad_path,
        autocad_version_hint: acad_version_hint,
        worker_binary_found: worker_found,
        worker_binary_path: worker_path,
        discovery_directory_exists: disc_exists,
        discovery_directory_path: disc_path,
        ipc_protocol_version: 1,
        supported_autocad_releases: vec!["AutoCAD 2027 (R26.0)".to_string()],
        plugin_bundle_version: env!("CARGO_PKG_VERSION").to_string(),
        checks,
        all_checks_passed,
    }
}

/// Summary of AutoCAD integration status returned by `cemp_autocad_status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AutocadStatusReport {
    pub worker_id: String,
    pub worker_health: String,
    pub worker_health_message: Option<String>,
    pub preflight: AutocadPreflightDiagnostics,
    pub instances: Vec<DiscoveredInstanceSummary>,
    pub active_instance_id: Option<String>,
    #[serde(default)]
    pub detected_host_release: Option<String>,
    #[serde(default)]
    pub attach_authorization_state: String,
    pub documents: Vec<AutoCadDocumentSummary>,
    pub skipped_records: Vec<String>,
}

/// Parameters for `cemp_autocad_status`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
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

/// Parameters for `cemp_autocad_drawing_preview_change`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadDrawingPreviewParams {
    /// Optional target AutoCAD instance ID. If omitted, selected automatically.
    pub instance_id: Option<String>,
    /// Optional target open document ID. If omitted, active document is targeted.
    pub document_id: Option<String>,
    /// Optional CEMP project ID for revision binding.
    pub project_id: Option<String>,
    /// Optional CEMP project revision string for revision binding.
    pub project_revision: Option<String>,
    /// Explicit unit override if drawing is Unitless.
    pub unit_override: Option<String>,
    /// Batch of closed drawing mutations to preview.
    pub batch: DrawingMutationBatchDto,
}

/// Parameters for `cemp_autocad_drawing_apply_change`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadDrawingApplyParams {
    /// Optional target AutoCAD instance ID.
    pub instance_id: Option<String>,
    /// Target open document ID (must match active document and preview token).
    pub document_id: String,
    /// Optional CEMP project ID for revision verification.
    pub project_id: Option<String>,
    /// Optional CEMP project revision string for revision verification.
    pub project_revision: Option<String>,
    /// Cryptographic preview token received from preview_change.
    pub preview_token: String,
    /// Mandatory explicit user approval flag. Must be true to apply mutations.
    pub approved: bool,
    /// Mandatory human or audit reference string identifying the approval.
    pub approval_reference: Option<String>,
    /// Exact batch of mutations to apply (must match previewed batch).
    pub batch: DrawingMutationBatchDto,
}

/// Parameters for `cemp_autocad_drawing_export_dxf_copy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutocadExportDxfCopyParams {
    /// Optional target AutoCAD instance ID.
    pub instance_id: Option<String>,
    /// Optional target document ID.
    pub document_id: Option<String>,
    /// Target path for the exported DXF deliverable (must have .dxf extension).
    pub target_path: String,
    /// Mandatory explicit approval flag for deliverable export.
    pub approved: bool,
    /// Mandatory human or audit approval reference.
    pub approval_reference: Option<String>,
}

/// Verification report returned by `cemp_autocad_drawing_export_dxf_copy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AutocadExportDxfReport {
    pub exported_path: String,
    pub file_size_bytes: u64,
    pub sha256_hex: String,
    pub verified_dxf_entities_count: usize,
    pub workflow_verified: bool,
    pub manifest_registered: bool,
}

/// Orchestrates the `cemp_autocad_status` workflow asynchronously.
pub async fn get_autocad_status_workflow(
    workspace: &Path,
    params: &AutocadStatusParams,
) -> Result<AutocadStatusReport, AutocadWorkflowError> {
    get_autocad_status_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_autocad_status` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn get_autocad_status_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadStatusParams,
) -> Result<AutocadStatusReport, AutocadWorkflowError> {
    get_autocad_status_workflow_inner(workspace, Some(slot), params).await
}

async fn get_autocad_status_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    params: &AutocadStatusParams,
) -> Result<AutocadStatusReport, AutocadWorkflowError> {
    let preflight = run_autocad_preflight_diagnostics();

    if !cfg!(windows) {
        return Ok(AutocadStatusReport {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            worker_health: "UnsupportedPlatform".to_string(),
            worker_health_message: Some(
                "AutoCAD worker requires Windows/x86_64 host platform.".to_string(),
            ),
            preflight,
            instances: Vec::new(),
            active_instance_id: None,
            detected_host_release: None,
            attach_authorization_state: "unsupported_platform".to_string(),
            documents: Vec::new(),
            skipped_records: Vec::new(),
        });
    }

    let worker_exe =
        locate_autocad_worker_exe().ok_or(AutocadWorkflowError::WorkerExecutableNotFound)?;

    let mut runtime = acquire_autocad_runtime(workspace, &worker_exe, slot).await?;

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

    runtime
        .finish_ephemeral(AUTOCAD_WORKER_ID, "normal workflow completion")
        .await;

    let detected_host_release = instances
        .iter()
        .find(|i| Some(&i.instance_id) == target_instance_id.as_ref())
        .map(|i| format!("{} ({})", i.product_name, i.product_version))
        .or_else(|| preflight.autocad_version_hint.clone());
    let attach_authorization_state = if target_instance_id.is_some() {
        "attached_read_ready_mutation_requires_approval".to_string()
    } else if preflight.autocad_installed {
        "host_installed_awaiting_running_instance".to_string()
    } else {
        "host_not_detected".to_string()
    };

    Ok(AutocadStatusReport {
        worker_id: AUTOCAD_WORKER_ID.to_string(),
        worker_health: health_str.to_string(),
        worker_health_message: health_msg,
        preflight,
        instances,
        active_instance_id: target_instance_id,
        detected_host_release,
        attach_authorization_state,
        documents,
        skipped_records: skipped,
    })
}

/// Orchestrates the `cemp_autocad_drawing_inspect` workflow asynchronously.
pub async fn inspect_drawing_workflow(
    workspace: &Path,
    params: &AutocadDrawingInspectParams,
) -> Result<AutocadInspectionReport, AutocadWorkflowError> {
    inspect_drawing_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_autocad_drawing_inspect` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn inspect_drawing_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadDrawingInspectParams,
) -> Result<AutocadInspectionReport, AutocadWorkflowError> {
    inspect_drawing_workflow_inner(workspace, Some(slot), params).await
}

async fn inspect_drawing_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    params: &AutocadDrawingInspectParams,
) -> Result<AutocadInspectionReport, AutocadWorkflowError> {
    if !cfg!(windows) {
        return Err(AutocadWorkflowError::UnsupportedPlatform(
            "AutoCAD drawing inspection requires Windows/x86_64 host platform.".to_string(),
        ));
    }

    let worker_exe =
        locate_autocad_worker_exe().ok_or(AutocadWorkflowError::WorkerExecutableNotFound)?;

    let mut runtime = acquire_autocad_runtime(workspace, &worker_exe, slot).await?;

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

    runtime
        .finish_ephemeral(AUTOCAD_WORKER_ID, "normal inspection completion")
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

    let mut registry = WorkerRegistry::new(
        trusted_roots,
        working_roots,
        WorkerAuditLog::new(DEFAULT_MAX_AUDIT_EVENTS),
    )
    .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

    crate::workers::autocad::register_autocad_worker(&mut registry, worker_exe, workspace)
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

    Ok(WorkerRuntime::new(registry, Some(workspace.to_path_buf())))
}

pub(crate) async fn acquire_autocad_runtime<'a>(
    workspace: &Path,
    worker_exe: &Path,
    slot: Option<&'a PersistentWorkerSlot>,
) -> Result<ScopedWorkerRuntime<'a>, AutocadWorkflowError> {
    let fingerprint = vec![workspace.to_path_buf(), worker_exe.to_path_buf()];
    acquire_scoped_runtime(
        slot,
        AUTOCAD_WORKER_ID,
        fingerprint,
        || create_autocad_worker_runtime(workspace, worker_exe),
        AutocadWorkflowError::WorkerRuntime,
    )
    .await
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

// -----------------------------------------------------------------------------
// M5.4 Controlled Drawing Mutations Workflows
// -----------------------------------------------------------------------------

/// Orchestrates the `cemp_autocad_drawing_preview_change` workflow asynchronously.
pub async fn preview_drawing_change_workflow(
    workspace: &Path,
    params: &AutocadDrawingPreviewParams,
) -> Result<DrawingPreviewResponse, AutocadWorkflowError> {
    preview_drawing_change_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_autocad_drawing_preview_change` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn preview_drawing_change_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadDrawingPreviewParams,
) -> Result<DrawingPreviewResponse, AutocadWorkflowError> {
    preview_drawing_change_workflow_inner(workspace, Some(slot), params).await
}

async fn preview_drawing_change_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    params: &AutocadDrawingPreviewParams,
) -> Result<DrawingPreviewResponse, AutocadWorkflowError> {
    params
        .batch
        .validate()
        .map_err(AutocadWorkflowError::MutationValidation)?;

    if !cfg!(windows) {
        return Err(AutocadWorkflowError::UnsupportedPlatform(
            "AutoCAD drawing mutations require Windows/x86_64 host platform.".to_string(),
        ));
    }

    let worker_exe =
        locate_autocad_worker_exe().ok_or(AutocadWorkflowError::WorkerExecutableNotFound)?;

    let mut runtime = acquire_autocad_runtime(workspace, &worker_exe, slot).await?;

    let preview_req = DrawingPreviewRequest {
        instance_id: params.instance_id.clone(),
        document_id: params.document_id.clone(),
        project_id: params.project_id.clone(),
        project_revision: params.project_revision.clone(),
        unit_override: params.unit_override.clone(),
        batch: params.batch.clone(),
    };

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            operation_id: format!("op-prev-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_AUTOCAD_DRAWING_PREVIEW_CHANGE.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationPreview,
                approved: false,
                approval_reference: None,
            },
            timeout_ms: 15_000,
            payload: serde_json::to_value(&preview_req)
                .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?,
        })
        .await
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

    runtime
        .finish_ephemeral(AUTOCAD_WORKER_ID, "normal preview completion")
        .await;

    if outcome.state != OperationState::Succeeded {
        let msg = outcome
            .error
            .map(|err| format!("{}: {}", err.code, err.message))
            .unwrap_or_else(|| "Preview operation failed in worker host.".to_string());
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_PREVIEW_CHANGE.to_string(),
            msg,
        ));
    }

    let raw_resp: DrawingPreviewResponse =
        serde_json::from_value(outcome.data.ok_or_else(|| {
            AutocadWorkflowError::Serialization("Missing data in preview response".into())
        })?)
        .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?;

    Ok(raw_resp)
}

/// Orchestrates the `cemp_autocad_drawing_apply_change` workflow asynchronously.
pub async fn apply_drawing_change_workflow(
    workspace: &Path,
    params: &AutocadDrawingApplyParams,
) -> Result<DrawingApplyResponse, AutocadWorkflowError> {
    apply_drawing_change_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_autocad_drawing_apply_change` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn apply_drawing_change_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadDrawingApplyParams,
) -> Result<DrawingApplyResponse, AutocadWorkflowError> {
    apply_drawing_change_workflow_inner(workspace, Some(slot), params).await
}

async fn apply_drawing_change_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    params: &AutocadDrawingApplyParams,
) -> Result<DrawingApplyResponse, AutocadWorkflowError> {
    if !params.approved {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "Explicit approval ('approved: true') is mandatory before applying drawing mutations."
                .to_string(),
        ));
    }

    let approval_ref = params.approval_reference.as_ref().ok_or_else(|| {
        AutocadWorkflowError::ApprovalRequired(
            "An approval_reference identifier is required when approved=true.".to_string(),
        )
    })?;

    if approval_ref.trim().is_empty() {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approval_reference cannot be empty or whitespace.".to_string(),
        ));
    }

    if params.preview_token.trim().is_empty() {
        return Err(AutocadWorkflowError::InvalidPreviewToken(
            "A valid preview_token is required to apply drawing changes.".to_string(),
        ));
    }

    params
        .batch
        .validate()
        .map_err(AutocadWorkflowError::MutationValidation)?;

    if !cfg!(windows) {
        return Err(AutocadWorkflowError::UnsupportedPlatform(
            "AutoCAD drawing mutations require Windows/x86_64 host platform.".to_string(),
        ));
    }

    let worker_exe =
        locate_autocad_worker_exe().ok_or(AutocadWorkflowError::WorkerExecutableNotFound)?;

    let replay_key = derive_autocad_replay_key(&params.preview_token);
    cemp_project::security::ApprovalLedger::consume_nonce_in_ledger(
        Some(workspace),
        "autocad_approval_ledger.json",
        "cemp.autocad.approval_ledger",
        &replay_key,
    )
    .map_err(AutocadWorkflowError::InvalidPreviewToken)?;

    let mut runtime = acquire_autocad_runtime(workspace, &worker_exe, slot).await?;

    let apply_req = DrawingApplyRequest {
        instance_id: params.instance_id.clone(),
        document_id: params.document_id.clone(),
        project_id: params.project_id.clone(),
        project_revision: params.project_revision.clone(),
        preview_token: params.preview_token.clone(),
        approved: true,
        approval_reference: approval_ref.clone(),
        batch: params.batch.clone(),
    };

    let mut op_context = OperationContext::default();
    if let Some(pid) = &params.project_id {
        op_context.project_id = Some(pid.clone());
    }
    if let Some(rev_str) = &params.project_revision {
        if let Ok(rev_num) = rev_str.parse::<u64>() {
            op_context.expected_revision = Some(rev_num);
        }
    }

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            operation_id: format!("op-apply-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_AUTOCAD_DRAWING_APPLY_CHANGE.to_string(),
            operation_context: op_context,
            permission_context: PermissionContext {
                granted_scope: PermissionScope::MutationApply,
                approved: true,
                approval_reference: Some(approval_ref.clone()),
            },
            timeout_ms: 30_000,
            payload: serde_json::to_value(&apply_req)
                .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?,
        })
        .await
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

    runtime
        .finish_ephemeral(AUTOCAD_WORKER_ID, "normal apply completion")
        .await;

    if outcome.state == OperationState::Uncertain {
        return Err(AutocadWorkflowError::UncertainState(
            "AutoCAD apply operation timed out or crashed; state is Uncertain and requires explicit reconciliation."
                .to_string(),
        ));
    }

    if outcome.state != OperationState::Succeeded {
        let msg = outcome
            .error
            .map(|err| format!("{}: {}", err.code, err.message))
            .unwrap_or_else(|| "Apply operation failed in worker host.".to_string());
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_APPLY_CHANGE.to_string(),
            msg,
        ));
    }

    let raw_resp: DrawingApplyResponse = serde_json::from_value(outcome.data.ok_or_else(|| {
        AutocadWorkflowError::Serialization("Missing data in apply response".into())
    })?)
    .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?;

    if raw_resp.transaction_state != "committed" {
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_APPLY_CHANGE.to_string(),
            format!(
                "Transaction was not committed (state: {})",
                raw_resp.transaction_state
            ),
        ));
    }

    Ok(raw_resp)
}

/// Orchestrates the `cemp_autocad_drawing_export_dxf_copy` workflow asynchronously.
pub async fn export_dxf_copy_workflow(
    workspace: &Path,
    params: &AutocadExportDxfCopyParams,
) -> Result<AutocadExportDxfReport, AutocadWorkflowError> {
    export_dxf_copy_workflow_inner(workspace, None, params).await
}

/// Orchestrates `cemp_autocad_drawing_export_dxf_copy` on a persistent server-scoped `WorkerRuntime` (`CORE-002`).
pub async fn export_dxf_copy_workflow_with_slot(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    params: &AutocadExportDxfCopyParams,
) -> Result<AutocadExportDxfReport, AutocadWorkflowError> {
    export_dxf_copy_workflow_inner(workspace, Some(slot), params).await
}

async fn export_dxf_copy_workflow_inner(
    workspace: &Path,
    slot: Option<&PersistentWorkerSlot>,
    params: &AutocadExportDxfCopyParams,
) -> Result<AutocadExportDxfReport, AutocadWorkflowError> {
    if !params.approved {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "Explicit approval ('approved: true') is mandatory before exporting deliverable DXF copy."
                .to_string(),
        ));
    }

    let approval_ref = params.approval_reference.as_ref().ok_or_else(|| {
        AutocadWorkflowError::ApprovalRequired(
            "An approval_reference identifier is required when approved=true for export."
                .to_string(),
        )
    })?;

    if approval_ref.trim().is_empty() {
        return Err(AutocadWorkflowError::ApprovalRequired(
            "approval_reference cannot be empty or whitespace.".to_string(),
        ));
    }

    let target_path = if Path::new(&params.target_path).is_absolute() {
        PathBuf::from(&params.target_path)
    } else {
        workspace.join(&params.target_path)
    };

    if target_path.extension().and_then(|s| s.to_str()) != Some("dxf") {
        return Err(AutocadWorkflowError::ExportVerification(
            "Export target_path must have a .dxf extension.".to_string(),
        ));
    }

    if !cfg!(windows) {
        return Err(AutocadWorkflowError::UnsupportedPlatform(
            "AutoCAD export requires Windows/x86_64 host platform.".to_string(),
        ));
    }

    if let Some(parent) = target_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let worker_exe =
        locate_autocad_worker_exe().ok_or(AutocadWorkflowError::WorkerExecutableNotFound)?;

    let mut runtime = acquire_autocad_runtime(workspace, &worker_exe, slot).await?;

    let export_req = ExportDxfCopyRequest {
        instance_id: params.instance_id.clone(),
        document_id: params.document_id.clone(),
        target_path: target_path.to_string_lossy().to_string(),
    };

    let outcome = runtime
        .execute_operation(WorkerExecutionRequest {
            worker_id: AUTOCAD_WORKER_ID.to_string(),
            operation_id: format!("op-exp-{}", uuid::Uuid::new_v4()),
            capability_id: CAP_AUTOCAD_DRAWING_EXPORT_DXF_COPY.to_string(),
            operation_context: OperationContext::default(),
            permission_context: PermissionContext {
                granted_scope: PermissionScope::DeliverableExport,
                approved: true,
                approval_reference: Some(approval_ref.clone()),
            },
            timeout_ms: 30_000,
            payload: serde_json::to_value(&export_req)
                .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?,
        })
        .await
        .map_err(|e| AutocadWorkflowError::WorkerRuntime(e.to_string()))?;

    runtime
        .finish_ephemeral(AUTOCAD_WORKER_ID, "normal export completion")
        .await;

    if outcome.state != OperationState::Succeeded {
        let msg = outcome
            .error
            .map(|err| format!("{}: {}", err.code, err.message))
            .unwrap_or_else(|| "Export operation failed in worker host.".to_string());
        return Err(AutocadWorkflowError::OperationFailed(
            CAP_AUTOCAD_DRAWING_EXPORT_DXF_COPY.to_string(),
            msg,
        ));
    }

    let raw_resp: ExportDxfCopyResponse =
        serde_json::from_value(outcome.data.ok_or_else(|| {
            AutocadWorkflowError::Serialization("Missing data in export response".into())
        })?)
        .map_err(|e| AutocadWorkflowError::Serialization(e.to_string()))?;

    // Host-side verification: file exists on disk, check bytes and SHA-256
    if !target_path.is_file() {
        return Err(AutocadWorkflowError::ExportVerification(format!(
            "Exported file does not exist at '{}'",
            target_path.display()
        )));
    }

    let bytes = std::fs::read(&target_path).map_err(|e| {
        AutocadWorkflowError::ExportVerification(format!("Failed to read exported DXF: {e}"))
    })?;

    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let computed_sha256 = format!("{:x}", hasher.finalize());

    if computed_sha256 != raw_resp.sha256_hex {
        return Err(AutocadWorkflowError::ExportVerification(format!(
            "SHA-256 digest mismatch on exported DXF: worker reported '{}', computed '{}'",
            raw_resp.sha256_hex, computed_sha256
        )));
    }

    // Verify entity structure with cemp-dxf
    let mut cursor = Cursor::new(&bytes);
    let dxf_result = DxfReader::read_from_reader(&mut cursor, &DxfImportOptions::default())
        .map_err(|e| {
            AutocadWorkflowError::DxfImport(format!(
                "Failed to parse exported DXF with cemp-dxf: {e}"
            ))
        })?;

    let entity_count = dxf_result.model.entities().len();

    // Register in manifest if manifest.json exists in workspace
    let manifest_registered = register_manifest_artifact_if_present(workspace, &target_path);

    Ok(AutocadExportDxfReport {
        exported_path: raw_resp.exported_path,
        file_size_bytes: bytes.len() as u64,
        sha256_hex: computed_sha256,
        verified_dxf_entities_count: entity_count,
        workflow_verified: true,
        manifest_registered,
    })
}

fn derive_autocad_replay_key(preview_token: &str) -> String {
    let trimmed = preview_token.trim();
    let digest = Sha256::digest(trimmed.as_bytes());
    format!("acad-tok-{}", &hex::encode(digest)[..48])
}

fn register_manifest_artifact_if_present(workspace: &Path, target_path: &Path) -> bool {
    let manifest_path = workspace.join("manifest.json");
    if !manifest_path.is_file() {
        return false;
    }

    let relative_path = match target_path.strip_prefix(workspace) {
        Ok(rel) => rel.to_string_lossy().to_string(),
        Err(_) => target_path.to_string_lossy().to_string(),
    };

    ArtifactManifest::register_artifact_with_lock(
        workspace,
        &relative_path,
        ArtifactType::DrawingDxf,
    )
    .is_ok()
}
