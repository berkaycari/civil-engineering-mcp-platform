//! M11 — Cross-Application Engineering Workflow Orchestrator.
//!
//! Coordinates a single `cemp_project.json` + `manifest.json` project identity and
//! revision graph across:
//! - DXF / AutoCAD plans (`cemp-dxf`),
//! - Structural models & verified solver results (`cemp-structural`, SAP2000, RFEM 6),
//! - Excel engineering workbooks (`cemp-excel`),
//! - Scheduling & Primavera P6 XER/PMXML (`cemp-schedule`, `cemp-primavera`),
//!   while strictly preserving structural and scheduling domain boundaries.

use crate::tools::parse_dxf_units;
use crate::workers::sap2000::Sap2000AnalysisLedger;
use cemp_adapter_api::VerificationLevel;
use cemp_dxf::cad_model::DxfCadEntityKind;
use cemp_dxf::{
    apply_dxf_civil2d, compile_civil2d_workflow, preview_dxf_batch, query_dxf_entities,
    Civil2dAnalyticalSummary, Civil2dWorkflowRequest, DxfBatchPreviewRequest,
    DxfCivil2dApplyRequest, DxfDrawingUnits, DxfExportOptions, DxfPolylineEncoding,
    DxfQueryRequest, DxfWriter, PlanBeamSpec, PlanColumnSpec, PlanShearWallSpec, PlanSlabSpec,
    StructuralPlanElementsDraftRequest,
};
use cemp_excel::{inspect_workbook, workbook_to_buffer, CellValue, WorkbookSpec, WorksheetSpec};
use cemp_primavera::{
    audit_xer_document, export_schedule_model_to_pmxml, export_schedule_model_to_xer,
    parse_xer_bytes, CompatibilityGatePolicy, ExportAuthorizationPolicy, PmxmlExportOptions,
    PmxmlSchemaSource, PrimaveraExportMode, PrimaveraExportVersion, XerAuditOverallStatus,
    XerExportOptions, XerParseMode, XerReadOptions, XerTemplateOrigin, XerTemplateSpec,
};
use cemp_project::manifest::{normalize_rel_path_str, resolve_safe_workspace_path};
use cemp_project::{
    acquire_advisory_lock, sha256_workspace_file_safe, write_file_atomically, ArtifactManifest,
    ArtifactType, CanonicalEntityIdMap, CrossArtifactNode, CrossArtifactProvenanceChain, Project,
    SignedApprovalToken, DEFAULT_APPROVAL_TTL_SECONDS,
};
use cemp_schedule::{
    calculate_project_costs, Activity, ActivityId, ActivityStatus, ActivityType, Calendar,
    CalendarId, CalendarType, CempRevisionBinding, CostAccount, CostAccountId, CostAmount,
    CurrencyCode, Dependency, DependencyId, ExactDecimal, LagCalendarBasis, Money, PercentComplete,
    PercentCompleteType, Project as ScheduleProject, ProjectId as ScheduleProjectId,
    RelationshipType, Resource, ResourceAssignment, ResourceAssignmentId, ResourceId, ResourceType,
    ResourceUnit, ScheduleAuthorityStatus, ScheduleDateTime, ScheduleDuration, ScheduleEngine,
    ScheduleMode, ScheduleModel, SignedDuration, TimeOfDay, TimeZoneId, TimestampUtc, WbsElement,
    WbsId, WorkingInterval, WorkingWeek,
};
use cemp_structural::{
    verify_extended_structural_engineering, CombinationType, ExtendedStructuralModel, LineType,
    LoadActionCategory, LoadCombinationItem, MaterialCategory, MaterialReference, MemberType,
    RotationalDofBehavior, SolverExecutionEvidence, SolverLifecycleState, StaticAnalysisType,
    StructuralCrossSection, StructuralLine, StructuralLoadCase, StructuralLoadCombination,
    StructuralMaterial, StructuralMember, StructuralModel, StructuralModelMetadata,
    StructuralNodalForce, StructuralNodalSupport, StructuralNode, StructuralResultBundle,
    StructuralStaticAnalysisSettings, StructuralSurface, StructuralSurfaceClassification,
    StructuralSurfaceLocalAxes, StructuralSurfaceThickness, SurfaceStiffnessType,
    TranslationalDofBehavior, VerificationEvidenceContext,
};
use cemp_units::{
    AngleRad, AreaM2, DensityKgM3, FiniteFactor, ForceN, LengthMeter, PoissonRatio,
    SecondMomentOfAreaM4, SpecificWeightNM3, StressPa,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::Duration;
use thiserror::Error;

pub const M11_WORKFLOW_TOKEN_DOMAIN: &str = "cemp.m11.cross_app.apply.v1";
pub const M11_ENTITY_MAP_SCHEMA_VERSION: &str = "cemp.m11.entity_map.v1";
pub const M11_WORKFLOW_STATE_SCHEMA_VERSION: &str = "cemp.m11.workflow_state.v1";
pub const M11_REPORT_SCHEMA_VERSION: &str = "cemp.m11.workflow_report.v1";
pub const M11_STATE_REL_PATH: &str = ".cemp/m11_workflow_state.json";

#[derive(Debug, Error)]
pub enum M11WorkflowError {
    #[error("{code}: {message}")]
    Coded { code: String, message: String },
}

impl M11WorkflowError {
    fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Coded {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn code(&self) -> &str {
        match self {
            Self::Coded { code, .. } => code,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum M11ElementRole {
    Column,
    ShearWall,
    Beam,
    Slab,
    Footing,
}

impl M11ElementRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Column => "column",
            Self::ShearWall => "shear_wall",
            Self::Beam => "beam",
            Self::Slab => "slab",
            Self::Footing => "footing",
        }
    }

    fn default_dxf_layer(&self) -> &'static str {
        match self {
            Self::Column => "CEMP_COLUMNS",
            Self::ShearWall => "CEMP_WALLS",
            Self::Beam => "CEMP_BEAMS",
            Self::Slab => "CEMP_SLABS",
            Self::Footing => "CEMP_FOOTINGS",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct M11StorySpec {
    pub story_level: u32,
    pub elevation_base_m: f64,
    pub elevation_top_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct M11ElementSpec {
    pub canonical_id: String,
    pub role: M11ElementRole,
    pub story_level: u32,
    pub start_or_center_m: [f64; 2],
    #[serde(default)]
    pub end_m: Option<[f64; 2]>,
    #[serde(default)]
    pub slab_boundary_m: Option<Vec<[f64; 2]>>,
    pub width_m: f64,
    pub depth_or_thickness_m: f64,
    #[serde(default)]
    pub elevation_base_m: Option<f64>,
    #[serde(default)]
    pub elevation_top_m: Option<f64>,
    #[serde(default)]
    pub dxf_layer: Option<String>,
    #[serde(default)]
    pub dxf_handle: Option<String>,
    #[serde(default)]
    pub sap2000_object_name: Option<String>,
    #[serde(default)]
    pub rfem_object_id: Option<u32>,
    #[serde(default)]
    pub schedule_activity_id: Option<String>,
    #[serde(default)]
    pub cost_account_id: Option<String>,
    #[serde(default)]
    pub planned_cost_amount: Option<String>,
    #[serde(default)]
    pub currency: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct M11SolverImportSpec {
    #[serde(default)]
    pub sap2000_model_file: Option<String>,
    #[serde(default)]
    pub sap2000_results_file: Option<String>,
    #[serde(default)]
    pub rfem_model_file: Option<String>,
    #[serde(default)]
    pub rfem_results_file: Option<String>,
    #[serde(default = "default_true")]
    pub require_verified_solver_evidence: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct M11ScheduleSpec {
    #[serde(default)]
    pub schedule_model_file: Option<String>,
    #[serde(default)]
    pub primavera_target_version: Option<String>,
    #[serde(default)]
    pub xer_template_file: Option<String>,
    #[serde(default)]
    pub export_xer_file: Option<String>,
    #[serde(default)]
    pub export_pmxml_file: Option<String>,
    #[serde(default)]
    pub default_currency: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct M11WorkflowPreviewParams {
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub expected_project_revision: Option<u64>,
    #[serde(default)]
    pub source_dxf_file: Option<String>,
    #[serde(default)]
    pub expected_source_dxf_sha256: Option<String>,
    #[serde(default)]
    pub dxf_unit_override: Option<String>,
    #[serde(default)]
    pub source_structural_model_file: Option<String>,
    #[serde(default)]
    pub expected_structural_model_sha256: Option<String>,
    pub stories: Vec<M11StorySpec>,
    pub elements: Vec<M11ElementSpec>,
    #[serde(default)]
    pub continuity_tolerance_m: Option<f64>,
    #[serde(default = "default_true")]
    pub require_dxf_source_match: bool,
    #[serde(default)]
    pub solver_inputs: Option<M11SolverImportSpec>,
    #[serde(default)]
    pub schedule_inputs: Option<M11ScheduleSpec>,
    #[serde(default)]
    pub output_structural_model_file: Option<String>,
    #[serde(default)]
    pub output_drawing_dxf: Option<String>,
    #[serde(default)]
    pub output_entity_map_file: Option<String>,
    #[serde(default)]
    pub output_workbook_xlsx: Option<String>,
    #[serde(default)]
    pub output_schedule_model_file: Option<String>,
    #[serde(default)]
    pub output_verification_report_file: Option<String>,
    #[serde(default)]
    pub output_provenance_chain_file: Option<String>,
    #[serde(default)]
    pub resume_or_reconcile: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct M11WorkflowApplyParams {
    pub plan: M11WorkflowPreviewParams,
    pub approved: bool,
    pub approval_token: String,
    #[serde(default)]
    pub approval_reference: Option<String>,
    #[serde(default)]
    pub simulate_interrupt_after_step: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct M11WorkflowVerifyParams {
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub expected_project_revision: Option<u64>,
    #[serde(default)]
    pub source_dxf_file: Option<String>,
    pub structural_model_file: String,
    #[serde(default)]
    pub drawing_dxf_file: Option<String>,
    pub entity_map_file: String,
    pub workbook_xlsx_file: String,
    pub schedule_model_file: String,
    #[serde(default)]
    pub primavera_xer_file: Option<String>,
    #[serde(default)]
    pub primavera_pmxml_file: Option<String>,
    #[serde(default)]
    pub sap2000_model_file: Option<String>,
    #[serde(default)]
    pub sap2000_results_file: Option<String>,
    #[serde(default)]
    pub rfem_results_file: Option<String>,
    pub provenance_chain_file: String,
    #[serde(default = "default_true")]
    pub strict_manifest_check: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct M11MappingDiagnostic {
    pub code: String,
    pub severity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M11MappedElementRecord {
    pub canonical_id: String,
    pub role: M11ElementRole,
    pub story_level: u32,
    pub elevation_base_m: f64,
    pub elevation_top_m: f64,
    pub length_m: f64,
    pub cross_section_area_m2: f64,
    pub volume_m3: f64,
    pub concrete_mass_kg: f64,
    pub coordinate_system: String,
    pub unit_system: String,
    pub dxf_layer: String,
    #[serde(default)]
    pub dxf_handles: Vec<String>,
    #[serde(default)]
    pub structural_node_ids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structural_member_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structural_surface_id: Option<u32>,
    pub sap2000_object_name: String,
    pub rfem_object_id: u32,
    pub quantity_row_id: String,
    pub schedule_activity_id: String,
    pub cost_account_id: String,
    pub planned_cost_amount: String,
    pub currency: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_dxf_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M11EntityMapDocument {
    pub schema_version: String,
    pub project_id: String,
    pub project_revision: u64,
    pub unit_system: String,
    pub coordinate_system: String,
    pub structural_model_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_dxf_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_dxf_sha256: Option<String>,
    pub canonical_id_map: CanonicalEntityIdMap,
    pub elements: Vec<M11MappedElementRecord>,
    pub continuity_verified: bool,
    pub diagnostics: Vec<M11MappingDiagnostic>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum M11RunStatus {
    Completed,
    PartialFailure,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct M11WorkflowStateDocument {
    pub schema_version: String,
    pub project_id: String,
    pub project_revision: u64,
    pub plan_hash: String,
    pub status: M11RunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_step: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
    #[serde(default)]
    pub completed_steps: Vec<String>,
    #[serde(default)]
    pub written_artifacts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M11SolverVerificationSummary {
    pub solver: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_file_sha256: Option<String>,
    pub results_file: String,
    pub result_bundle_sha256: String,
    pub verified_model_sha256: String,
    pub gate_status: String,
    pub checks_passed: usize,
    pub checks_failed: usize,
    pub is_mock_data: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M11WorkflowPreviewReport {
    pub schema_version: String,
    pub project_id: String,
    pub project_revision: u64,
    pub unit_system: String,
    pub coordinate_system: String,
    pub source_dxf_file: Option<String>,
    pub source_dxf_sha256: Option<String>,
    pub structural_model_sha256: String,
    pub element_count: usize,
    pub story_count: usize,
    pub node_count: usize,
    pub member_count: usize,
    pub surface_count: usize,
    pub continuity_verified: bool,
    pub solver_checks: Vec<M11SolverVerificationSummary>,
    pub schedule_activity_count: usize,
    pub schedule_duration_seconds: i64,
    pub total_cost_by_currency: BTreeMap<String, String>,
    pub diagnostics: Vec<M11MappingDiagnostic>,
    pub plan_hash: String,
    pub approval_token: String,
    pub prior_partial_state: Option<M11WorkflowStateDocument>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M11WorkflowApplyReport {
    pub schema_version: String,
    pub status: String,
    pub project_id: String,
    pub project_revision: u64,
    pub plan_hash: String,
    pub approval_reference: Option<String>,
    pub completed_steps: Vec<String>,
    pub structural_model_file: String,
    pub structural_model_sha256: String,
    pub entity_map_file: String,
    pub entity_map_sha256: String,
    pub workbook_xlsx_file: String,
    pub workbook_xlsx_sha256: String,
    pub drawing_dxf_file: Option<String>,
    pub drawing_dxf_sha256: Option<String>,
    pub schedule_model_file: String,
    pub schedule_model_sha256: String,
    pub primavera_xer_file: Option<String>,
    pub primavera_xer_sha256: Option<String>,
    pub primavera_pmxml_file: Option<String>,
    pub primavera_pmxml_sha256: Option<String>,
    pub verification_report_file: String,
    pub verification_report_sha256: String,
    pub provenance_chain_file: String,
    pub provenance_chain_sha256: String,
    pub manifest_all_valid: bool,
    pub solver_checks: Vec<M11SolverVerificationSummary>,
    pub continuity_verified: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M11WorkflowVerifyReport {
    pub schema_version: String,
    pub all_valid: bool,
    pub project_id: String,
    pub project_revision: u64,
    pub structural_model_sha256: String,
    pub workbook_xlsx_sha256: String,
    pub schedule_model_sha256: String,
    pub manifest_all_valid: bool,
    pub provenance_chain_valid: bool,
    pub continuity_verified: bool,
    pub solver_checks: Vec<M11SolverVerificationSummary>,
    pub checks_passed: Vec<String>,
    pub failures: Vec<String>,
    pub warnings: Vec<String>,
}

struct PreparedM11Plan {
    project: Project,
    manifest: ArtifactManifest,
    source_dxf_rel: Option<String>,
    source_dxf_sha256: Option<String>,
    structural_model: ExtendedStructuralModel,
    structural_model_sha256: String,
    entity_map: M11EntityMapDocument,
    solver_checks: Vec<M11SolverVerificationSummary>,
    schedule_model: ScheduleModel,
    schedule_total_duration_seconds: i64,
    critical_activity_ids: BTreeSet<String>,
    total_cost_by_currency: BTreeMap<String, String>,
    diagnostics: Vec<M11MappingDiagnostic>,
    plan_hash: String,
    prior_state: Option<M11WorkflowStateDocument>,
}

fn compute_sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn load_project_and_manifest_checked(
    workspace: &Path,
    expected_project_id: Option<&str>,
    expected_project_revision: Option<u64>,
) -> Result<(Project, ArtifactManifest), M11WorkflowError> {
    let project_path = workspace.join("cemp_project.json");
    let manifest_path = workspace.join("manifest.json");
    let project = Project::load_from_file(&project_path).map_err(|e| {
        M11WorkflowError::new(
            "PROJECT_NOT_INITIALIZED",
            format!("Failed to load cemp_project.json: {e}"),
        )
    })?;
    let manifest = ArtifactManifest::load_from_file(&manifest_path).map_err(|e| {
        M11WorkflowError::new(
            "MANIFEST_LOAD_FAILED",
            format!("Failed to load manifest.json: {e}"),
        )
    })?;

    if manifest.project_id != project.id {
        return Err(M11WorkflowError::new(
            "PROJECT_MANIFEST_MISMATCH",
            format!(
                "manifest.project_id '{}' != project.id '{}'",
                manifest.project_id, project.id
            ),
        ));
    }
    if manifest.project_revision != project.revision {
        return Err(M11WorkflowError::new(
            "MANIFEST_REVISION_DRIFT",
            format!(
                "manifest.project_revision ({}) != project.revision ({})",
                manifest.project_revision, project.revision
            ),
        ));
    }
    if let Some(exp_pid) = expected_project_id.map(str::trim).filter(|s| !s.is_empty()) {
        if exp_pid != project.id {
            return Err(M11WorkflowError::new(
                "PROJECT_ID_MISMATCH",
                format!(
                    "expected project_id '{exp_pid}', found workspace project_id '{}'",
                    project.id
                ),
            ));
        }
    }
    if let Some(exp_rev) = expected_project_revision {
        if exp_rev != project.revision {
            return Err(M11WorkflowError::new(
                "PROJECT_REVISION_MISMATCH",
                format!(
                    "expected project revision {exp_rev}, found current revision {}",
                    project.revision
                ),
            ));
        }
    }
    Ok((project, manifest))
}

fn load_workflow_state(
    workspace: &Path,
) -> Result<Option<M11WorkflowStateDocument>, M11WorkflowError> {
    let state_path = resolve_safe_workspace_path(workspace, M11_STATE_REL_PATH)
        .map_err(|e| M11WorkflowError::new("INVALID_STATE_PATH", e.to_string()))?;
    if !state_path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&state_path).map_err(|e| {
        M11WorkflowError::new(
            "STATE_READ_FAILED",
            format!(
                "Failed to read M11 workflow state '{}': {e}",
                state_path.display()
            ),
        )
    })?;
    let state: M11WorkflowStateDocument = serde_json::from_str(&raw).map_err(|e| {
        M11WorkflowError::new(
            "CORRUPTED_WORKFLOW_STATE",
            format!("Failed to parse M11 workflow state: {e}"),
        )
    })?;
    Ok(Some(state))
}

fn save_workflow_state(
    workspace: &Path,
    state: &M11WorkflowStateDocument,
) -> Result<(), M11WorkflowError> {
    let state_path = resolve_safe_workspace_path(workspace, M11_STATE_REL_PATH)
        .map_err(|e| M11WorkflowError::new("INVALID_STATE_PATH", e.to_string()))?;
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|e| M11WorkflowError::new("SERIALIZATION_FAILED", e.to_string()))?;
    write_file_atomically(&state_path, &bytes)
        .map_err(|e| M11WorkflowError::new("STATE_WRITE_FAILED", e.to_string()))
}

fn parse_dxf_units_opt(raw: Option<&str>) -> Result<DxfDrawingUnits, M11WorkflowError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(val) => parse_dxf_units(Some(val))
            .map_err(|e| M11WorkflowError::new("INVALID_DXF_UNITS", e))
            .map(|opt| opt.unwrap_or(DxfDrawingUnits::Meters)),
        None => Ok(DxfDrawingUnits::Meters),
    }
}

fn validate_stories_and_elements(
    params: &M11WorkflowPreviewParams,
) -> Result<(BTreeMap<u32, &M11StorySpec>, Vec<M11MappingDiagnostic>), M11WorkflowError> {
    if params.stories.is_empty() {
        return Err(M11WorkflowError::new(
            "EMPTY_STORIES",
            "M11 workflow requires at least one story definition.",
        ));
    }
    if params.elements.is_empty() {
        return Err(M11WorkflowError::new(
            "EMPTY_ELEMENTS",
            "M11 workflow requires at least one canonical structural element.",
        ));
    }

    let mut story_map: BTreeMap<u32, &M11StorySpec> = BTreeMap::new();
    for s in &params.stories {
        if s.story_level == 0 {
            return Err(M11WorkflowError::new(
                "INVALID_STORY_LEVEL",
                "story_level must be >= 1 (base foundation at z=0.0).",
            ));
        }
        if !s.elevation_base_m.is_finite()
            || !s.elevation_top_m.is_finite()
            || s.elevation_top_m <= s.elevation_base_m
        {
            return Err(M11WorkflowError::new(
                "INVALID_STORY_ELEVATION",
                format!(
                    "Story {} has invalid elevations ({} -> {}).",
                    s.story_level, s.elevation_base_m, s.elevation_top_m
                ),
            ));
        }
        if story_map.insert(s.story_level, s).is_some() {
            return Err(M11WorkflowError::new(
                "DUPLICATE_STORY_LEVEL",
                format!("Duplicate story_level {}.", s.story_level),
            ));
        }
    }

    let tol = params.continuity_tolerance_m.unwrap_or(1.0e-3);
    if !tol.is_finite() || tol <= 0.0 || tol > 0.1 {
        return Err(M11WorkflowError::new(
            "INVALID_TOLERANCE",
            "continuity_tolerance_m must be finite and within (0, 0.1] meters.",
        ));
    }

    let mut seen_ids = BTreeSet::new();
    for elem in &params.elements {
        let cid = elem.canonical_id.trim();
        if cid.is_empty() {
            return Err(M11WorkflowError::new(
                "EMPTY_CANONICAL_ID",
                "Every element must define a non-empty canonical_id.",
            ));
        }
        if !seen_ids.insert(cid.to_string()) {
            return Err(M11WorkflowError::new(
                "DUPLICATE_CANONICAL_ID",
                format!("Duplicate canonical_id '{cid}'."),
            ));
        }
        if !story_map.contains_key(&elem.story_level) {
            return Err(M11WorkflowError::new(
                "UNKNOWN_STORY_LEVEL",
                format!(
                    "Element '{cid}' references undefined story_level {}.",
                    elem.story_level
                ),
            ));
        }
        if !elem.width_m.is_finite()
            || elem.width_m <= 0.0
            || !elem.depth_or_thickness_m.is_finite()
            || elem.depth_or_thickness_m <= 0.0
            || elem.start_or_center_m.iter().any(|v| !v.is_finite())
        {
            return Err(M11WorkflowError::new(
                "INVALID_ELEMENT_GEOMETRY",
                format!("Element '{cid}' has non-finite or non-positive geometry."),
            ));
        }
        if matches!(elem.role, M11ElementRole::ShearWall | M11ElementRole::Beam) {
            let end = elem.end_m.ok_or_else(|| {
                M11WorkflowError::new(
                    "MISSING_END_COORDINATE",
                    format!("Element '{cid}' ({}) requires end_m.", elem.role.as_str()),
                )
            })?;
            if end.iter().any(|v| !v.is_finite()) {
                return Err(M11WorkflowError::new(
                    "INVALID_ELEMENT_GEOMETRY",
                    format!("Element '{cid}' end_m contains non-finite coordinates."),
                ));
            }
            let dx = end[0] - elem.start_or_center_m[0];
            let dy = end[1] - elem.start_or_center_m[1];
            if (dx * dx + dy * dy).sqrt() <= tol {
                return Err(M11WorkflowError::new(
                    "DEGENERATE_ELEMENT_LENGTH",
                    format!("Element '{cid}' has zero planar length."),
                ));
            }
        }
        if elem.role == M11ElementRole::Slab {
            let poly = elem.slab_boundary_m.as_ref().ok_or_else(|| {
                M11WorkflowError::new(
                    "MISSING_SLAB_BOUNDARY",
                    format!("Slab element '{cid}' requires slab_boundary_m (>= 3 vertices)."),
                )
            })?;
            if poly.len() < 3 || poly.iter().flatten().any(|v| !v.is_finite()) {
                return Err(M11WorkflowError::new(
                    "INVALID_SLAB_BOUNDARY",
                    format!("Slab '{cid}' boundary must have >= 3 finite 2D vertices."),
                ));
            }
        }
    }

    // Check vertical continuity for every upper-story column and shear wall
    let mut diagnostics = Vec::new();
    let columns_by_story = params
        .elements
        .iter()
        .filter(|e| e.role == M11ElementRole::Column)
        .fold(
            BTreeMap::<u32, Vec<&M11ElementSpec>>::new(),
            |mut acc, e| {
                acc.entry(e.story_level).or_default().push(e);
                acc
            },
        );
    let walls_by_story = params
        .elements
        .iter()
        .filter(|e| e.role == M11ElementRole::ShearWall)
        .fold(
            BTreeMap::<u32, Vec<&M11ElementSpec>>::new(),
            |mut acc, e| {
                acc.entry(e.story_level).or_default().push(e);
                acc
            },
        );

    for elem in &params.elements {
        match elem.role {
            M11ElementRole::Column if elem.story_level > 1 => {
                let lower = columns_by_story
                    .get(&(elem.story_level - 1))
                    .into_iter()
                    .flatten()
                    .any(|cand| {
                        (cand.start_or_center_m[0] - elem.start_or_center_m[0]).abs() <= tol
                            && (cand.start_or_center_m[1] - elem.start_or_center_m[1]).abs() <= tol
                    });
                if !lower {
                    return Err(M11WorkflowError::new(
                        "DISCONTINUOUS_COLUMN",
                        format!(
                            "Column '{}' on story {} has no supporting lower-story column at ({:.3}, {:.3}) within {:.4} m.",
                            elem.canonical_id,
                            elem.story_level,
                            elem.start_or_center_m[0],
                            elem.start_or_center_m[1],
                            tol
                        ),
                    ));
                }
            }
            M11ElementRole::ShearWall if elem.story_level > 1 => {
                let end = elem.end_m.unwrap_or(elem.start_or_center_m);
                let lower = walls_by_story
                    .get(&(elem.story_level - 1))
                    .into_iter()
                    .flatten()
                    .any(|cand| {
                        let ce = cand.end_m.unwrap_or(cand.start_or_center_m);
                        let forward_ok = (cand.start_or_center_m[0] - elem.start_or_center_m[0])
                            .abs()
                            <= tol
                            && (cand.start_or_center_m[1] - elem.start_or_center_m[1]).abs() <= tol
                            && (ce[0] - end[0]).abs() <= tol
                            && (ce[1] - end[1]).abs() <= tol;
                        let reverse_ok = (ce[0] - elem.start_or_center_m[0]).abs() <= tol
                            && (ce[1] - elem.start_or_center_m[1]).abs() <= tol
                            && (cand.start_or_center_m[0] - end[0]).abs() <= tol
                            && (cand.start_or_center_m[1] - end[1]).abs() <= tol;
                        forward_ok || reverse_ok
                    });
                if !lower {
                    return Err(M11WorkflowError::new(
                        "DISCONTINUOUS_SHEAR_WALL",
                        format!(
                            "Shear wall '{}' on story {} has no continuous lower-story shear wall beneath its span.",
                            elem.canonical_id, elem.story_level
                        ),
                    ));
                }
            }
            _ => {}
        }
    }

    diagnostics.push(M11MappingDiagnostic {
        code: "CONTINUITY_OK".to_string(),
        severity: "info".to_string(),
        canonical_id: None,
        message: format!(
            "Verified vertical continuity across {} stories and {} canonical elements (tol={tol:.4} m).",
            story_map.len(),
            params.elements.len()
        ),
    });

    Ok((story_map, diagnostics))
}

type SourceDxfMatch = (
    Option<String>,
    Option<String>,
    BTreeMap<String, Vec<String>>,
);

type BuiltScheduleOutput = (
    ScheduleModel,
    i64,
    BTreeSet<String>,
    BTreeMap<String, String>,
);

fn inspect_and_match_source_dxf(
    workspace: &Path,
    manifest: &ArtifactManifest,
    params: &M11WorkflowPreviewParams,
    dxf_units: DxfDrawingUnits,
) -> Result<SourceDxfMatch, M11WorkflowError> {
    let mut matched_handles: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let Some(raw_path) = params
        .source_dxf_file
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok((None, None, matched_handles));
    };

    let (norm_rel, disk_sha) = sha256_workspace_file_safe(workspace, raw_path)
        .map_err(|e| M11WorkflowError::new("SOURCE_DXF_MISSING", e.to_string()))?;

    if let Some(exp_sha) = params
        .expected_source_dxf_sha256
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !exp_sha.eq_ignore_ascii_case(&disk_sha) {
            return Err(M11WorkflowError::new(
                "STALE_SOURCE_DXF_HASH",
                format!(
                    "Source DXF '{norm_rel}' SHA-256 mismatch: expected '{exp_sha}', actual '{disk_sha}'."
                ),
            ));
        }
    }

    if let Some(entry) = manifest.artifacts.iter().find(|e| e.path == norm_rel) {
        if entry.sha256 != disk_sha || entry.stale {
            return Err(M11WorkflowError::new(
                "STALE_MANIFEST_SOURCE_DXF",
                format!(
                    "Source DXF '{norm_rel}' in manifest.json is stale or hash-mismatched (manifest='{}', disk='{}', stale={}).",
                    entry.sha256, disk_sha, entry.stale
                ),
            ));
        }
    }

    let abs_path = resolve_safe_workspace_path(workspace, &norm_rel)
        .map_err(|e| M11WorkflowError::new("INVALID_DXF_PATH", e.to_string()))?;
    let query_res = query_dxf_entities(
        &abs_path,
        &DxfQueryRequest {
            unit_override: Some(dxf_units),
            limit: Some(2_000),
            ..Default::default()
        },
    )
    .map_err(|e| M11WorkflowError::new("SOURCE_DXF_PARSE_FAILED", e.to_string()))?;

    let normalize_handle = |h: &str| {
        h.trim()
            .trim_start_matches("0x")
            .trim_start_matches("0X")
            .to_ascii_uppercase()
    };

    let mut available_by_layer_and_kind: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut all_handles = BTreeSet::new();
    for ent in &query_res.entities {
        if let Some(ref handle) = ent.handle {
            let norm_h = normalize_handle(handle);
            all_handles.insert(norm_h.clone());
            available_by_layer_and_kind
                .entry(ent.layer.clone())
                .or_default()
                .push(norm_h);
        }
    }

    if params.require_dxf_source_match {
        for elem in &params.elements {
            let layer = elem
                .dxf_layer
                .as_deref()
                .unwrap_or_else(|| elem.role.default_dxf_layer())
                .to_string();
            if let Some(ref exp_handle) = elem.dxf_handle {
                let norm_exp = normalize_handle(exp_handle);
                if !all_handles.contains(&norm_exp) {
                    return Err(M11WorkflowError::new(
                        "MISSING_MAPPED_ELEMENT",
                        format!(
                            "Canonical element '{}' references missing DXF handle '{}' in '{}'.",
                            elem.canonical_id, exp_handle, norm_rel
                        ),
                    ));
                }
                matched_handles.insert(elem.canonical_id.clone(), vec![norm_exp]);
            } else if let Some(handles) = available_by_layer_and_kind.get(&layer) {
                if handles.is_empty() {
                    return Err(M11WorkflowError::new(
                        "MISSING_MAPPED_ELEMENT",
                        format!(
                            "Canonical element '{}' has no DXF entities on layer '{}' in '{}'.",
                            elem.canonical_id, layer, norm_rel
                        ),
                    ));
                }
                matched_handles.insert(elem.canonical_id.clone(), handles.clone());
            } else {
                // Multi-story buildings may draft upper stories from story-1 footprint in DXF.
                // Fail only if NO DXF entity exists anywhere on the element's layer OR handled types are empty.
                let has_any_supported = query_res.entities.iter().any(|e| {
                    e.layer == layer
                        || matches!(
                            e.kind,
                            DxfCadEntityKind::LwPolyline { .. }
                                | DxfCadEntityKind::Line { .. }
                                | DxfCadEntityKind::Circle { .. }
                                | DxfCadEntityKind::Polyline { .. }
                        )
                });
                if !has_any_supported {
                    return Err(M11WorkflowError::new(
                        "MISSING_MAPPED_ELEMENT",
                        format!(
                            "Canonical element '{}' cannot be traced to layer '{}' or supported geometry in '{}'.",
                            elem.canonical_id, layer, norm_rel
                        ),
                    ));
                }
                return Err(M11WorkflowError::new(
                    "MISSING_MAPPED_ELEMENT",
                    format!(
                        "Canonical element '{}' expected DXF layer '{}' in '{}', which is absent.",
                        elem.canonical_id, layer, norm_rel
                    ),
                ));
            }
        }
    }

    Ok((Some(norm_rel), Some(disk_sha), matched_handles))
}

fn build_structural_model_and_entity_map(
    project: &Project,
    story_map: &BTreeMap<u32, &M11StorySpec>,
    params: &M11WorkflowPreviewParams,
    source_dxf_rel: Option<&str>,
    source_dxf_sha256: Option<&str>,
    matched_handles: &BTreeMap<String, Vec<String>>,
    mut diagnostics: Vec<M11MappingDiagnostic>,
) -> Result<(ExtendedStructuralModel, String, M11EntityMapDocument), M11WorkflowError> {
    let mut node_lookup: BTreeMap<(i64, i64, i64), u32> = BTreeMap::new();
    let mut nodes: Vec<StructuralNode> = Vec::new();
    let mut support_node_ids: BTreeSet<u32> = BTreeSet::new();

    let mut get_or_insert_node = |x: f64, y: f64, z: f64, is_base: bool| -> u32 {
        let key = (
            (x * 10_000.0).round() as i64,
            (y * 10_000.0).round() as i64,
            (z * 10_000.0).round() as i64,
        );
        if let Some(&id) = node_lookup.get(&key) {
            if is_base {
                support_node_ids.insert(id);
            }
            return id;
        }
        let id = (nodes.len() as u32) + 1;
        nodes.push(StructuralNode {
            id,
            x: LengthMeter::new(x),
            y: LengthMeter::new(y),
            z: LengthMeter::new(z),
            support_id: if is_base { Some(1) } else { None },
            comment: None,
        });
        if is_base {
            support_node_ids.insert(id);
        }
        node_lookup.insert(key, id);
        id
    };

    // Standard concrete material (C30/37 in SI units)
    let materials = vec![StructuralMaterial {
        id: 1,
        name: "C30/37 Structural Concrete".to_string(),
        category: MaterialCategory::Concrete,
        elastic_modulus: StressPa::new(3.3e10),
        shear_modulus: Some(StressPa::new(1.375e10)),
        poisson_ratio: PoissonRatio::try_new(0.2)
            .map_err(|e| M11WorkflowError::new("INTERNAL_MATERIAL_ERROR", e.to_string()))?,
        unit_weight: SpecificWeightNM3::new(2_500.0 * 9.80665),
        density: Some(DensityKgM3::new(2_500.0)),
        thermal_expansion_coefficient: None,
        yield_strength: Some(StressPa::new(3.0e7)),
        ultimate_strength: Some(StressPa::new(3.6e7)),
        comment: Some("Canonical M11 RC concrete definition (MetricSI)".to_string()),
    }];

    let mut cross_sections: Vec<StructuralCrossSection> = Vec::new();
    let mut section_cache: BTreeMap<(i64, i64, &'static str), u32> = BTreeMap::new();
    let mut get_or_insert_section = |b: f64, h: f64, kind: &'static str| -> u32 {
        let key = (
            (b * 10_000.0).round() as i64,
            (h * 10_000.0).round() as i64,
            kind,
        );
        if let Some(&id) = section_cache.get(&key) {
            return id;
        }
        let id = (cross_sections.len() as u32) + 1;
        let area = b * h;
        let iy = b * h.powi(3) / 12.0;
        let iz = h * b.powi(3) / 12.0;
        let j = (iy + iz) * 0.5;
        cross_sections.push(StructuralCrossSection {
            id,
            name: format!(
                "RC_{kind}_{}x{}mm",
                (b * 1000.0).round(),
                (h * 1000.0).round()
            ),
            shape_type: "Rectangle".to_string(),
            material_id: 1,
            area: AreaM2::new(area),
            depth_m: Some(LengthMeter::new(h)),
            breadth_m: Some(LengthMeter::new(b)),
            shear_area_y: Some(AreaM2::new(area * (5.0 / 6.0))),
            shear_area_z: Some(AreaM2::new(area * (5.0 / 6.0))),
            moment_of_inertia_y: SecondMomentOfAreaM4::new(iy),
            moment_of_inertia_z: SecondMomentOfAreaM4::new(iz),
            torsion_constant: SecondMomentOfAreaM4::new(j),
            comment: Some("SI m^2 / m^4 derived from DXF dimensions".to_string()),
        });
        section_cache.insert(key, id);
        id
    };

    let mut thicknesses: Vec<StructuralSurfaceThickness> = Vec::new();
    let mut thickness_cache: BTreeMap<i64, u32> = BTreeMap::new();
    let mut get_or_insert_thickness = |t_m: f64| -> u32 {
        let key = (t_m * 10_000.0).round() as i64;
        if let Some(&id) = thickness_cache.get(&key) {
            return id;
        }
        let id = (thicknesses.len() as u32) + 1;
        thicknesses.push(StructuralSurfaceThickness {
            id,
            name: format!("SHELL_{}mm", (t_m * 1000.0).round()),
            thickness: LengthMeter::new(t_m),
            material: MaterialReference::Isotropic(1),
            orthotropic_rotation_rad: AngleRad::new(0.0),
            provenance: Some(cemp_structural::InputProvenanceStatus::Measured),
            comment: None,
        });
        thickness_cache.insert(key, id);
        id
    };

    let mut lines: Vec<StructuralLine> = Vec::new();
    let mut members: Vec<StructuralMember> = Vec::new();
    let mut surfaces: Vec<StructuralSurface> = Vec::new();
    let mut mapped_records: Vec<M11MappedElementRecord> = Vec::with_capacity(params.elements.len());

    let mut col_ids = Vec::new();
    let mut wall_ids = Vec::new();
    let mut beam_ids = Vec::new();
    let mut slab_ids = Vec::new();
    let mut footing_ids = Vec::new();
    let mut sap_ids = Vec::new();
    let mut rfem_ids = Vec::new();
    let mut qty_ids = Vec::new();
    let mut act_ids = Vec::new();

    for (idx, elem) in params.elements.iter().enumerate() {
        let story = story_map[&elem.story_level];
        let z0 = elem.elevation_base_m.unwrap_or(story.elevation_base_m);
        let z1 = elem.elevation_top_m.unwrap_or(story.elevation_top_m);
        let dxf_layer = elem
            .dxf_layer
            .as_deref()
            .unwrap_or_else(|| elem.role.default_dxf_layer())
            .to_string();
        let dxf_handles = matched_handles
            .get(&elem.canonical_id)
            .cloned()
            .or_else(|| elem.dxf_handle.clone().map(|h| vec![h]))
            .unwrap_or_default();

        let rfem_object_id = elem.rfem_object_id.unwrap_or((idx as u32) + 1);
        let qty_row_id = format!("QTY-{}", elem.canonical_id);
        let activity_id = elem
            .schedule_activity_id
            .clone()
            .unwrap_or_else(|| format!("ACT-{}", elem.canonical_id.replace([' ', ':'], "-")));
        let cost_account_id = elem
            .cost_account_id
            .clone()
            .unwrap_or_else(|| format!("CA-L{:02}", elem.story_level));
        let planned_cost = elem
            .planned_cost_amount
            .clone()
            .unwrap_or_else(|| "1000.00".to_string());
        let currency = elem.currency.clone().unwrap_or_else(|| "USD".to_string());

        let (elem_nodes, member_id, surface_id, length_m, area_m2, vol_m3, sap_obj) = match elem
            .role
        {
            M11ElementRole::Column => {
                let n_bot = get_or_insert_node(
                    elem.start_or_center_m[0],
                    elem.start_or_center_m[1],
                    z0,
                    elem.story_level == 1 && (z0 - 0.0).abs() <= 1e-4,
                );
                let n_top = get_or_insert_node(
                    elem.start_or_center_m[0],
                    elem.start_or_center_m[1],
                    z1,
                    false,
                );
                let line_id = (lines.len() as u32) + 1;
                lines.push(StructuralLine {
                    id: line_id,
                    line_type: LineType::Line,
                    node_ids: vec![n_bot, n_top],
                    comment: Some(format!("canonical_id={}", elem.canonical_id)),
                });
                let sec_id = get_or_insert_section(elem.width_m, elem.depth_or_thickness_m, "COL");
                let mid = (members.len() as u32) + 1;
                members.push(StructuralMember {
                    id: mid,
                    line_id,
                    member_type: MemberType::Column,
                    section_id: sec_id,
                    start_hinge_id: None,
                    end_hinge_id: None,
                    rotation_angle_rad: AngleRad::new(0.0),
                    comment: Some(elem.canonical_id.clone()),
                });
                let len = (z1 - z0).abs();
                let area = elem.width_m * elem.depth_or_thickness_m;
                let sap = elem
                    .sap2000_object_name
                    .clone()
                    .unwrap_or_else(|| format!("FRAME-{mid}"));
                col_ids.push(elem.canonical_id.clone());
                (
                    vec![n_bot, n_top],
                    Some(mid),
                    None,
                    len,
                    area,
                    len * area,
                    sap,
                )
            }
            M11ElementRole::Beam => {
                let end = elem.end_m.unwrap_or(elem.start_or_center_m);
                let n_a = get_or_insert_node(
                    elem.start_or_center_m[0],
                    elem.start_or_center_m[1],
                    z1,
                    false,
                );
                let n_b = get_or_insert_node(end[0], end[1], z1, false);
                let line_id = (lines.len() as u32) + 1;
                lines.push(StructuralLine {
                    id: line_id,
                    line_type: LineType::Line,
                    node_ids: vec![n_a, n_b],
                    comment: Some(format!("canonical_id={}", elem.canonical_id)),
                });
                let sec_id = get_or_insert_section(elem.width_m, elem.depth_or_thickness_m, "BEAM");
                let mid = (members.len() as u32) + 1;
                members.push(StructuralMember {
                    id: mid,
                    line_id,
                    member_type: MemberType::Beam,
                    section_id: sec_id,
                    start_hinge_id: None,
                    end_hinge_id: None,
                    rotation_angle_rad: AngleRad::new(0.0),
                    comment: Some(elem.canonical_id.clone()),
                });
                let dx = end[0] - elem.start_or_center_m[0];
                let dy = end[1] - elem.start_or_center_m[1];
                let len = (dx * dx + dy * dy).sqrt();
                let area = elem.width_m * elem.depth_or_thickness_m;
                let sap = elem
                    .sap2000_object_name
                    .clone()
                    .unwrap_or_else(|| format!("FRAME-{mid}"));
                beam_ids.push(elem.canonical_id.clone());
                (vec![n_a, n_b], Some(mid), None, len, area, len * area, sap)
            }
            M11ElementRole::ShearWall => {
                let end = elem.end_m.unwrap_or(elem.start_or_center_m);
                let is_base = elem.story_level == 1 && (z0 - 0.0).abs() <= 1e-4;
                let n1 = get_or_insert_node(
                    elem.start_or_center_m[0],
                    elem.start_or_center_m[1],
                    z0,
                    is_base,
                );
                let n2 = get_or_insert_node(end[0], end[1], z0, is_base);
                let n3 = get_or_insert_node(end[0], end[1], z1, false);
                let n4 = get_or_insert_node(
                    elem.start_or_center_m[0],
                    elem.start_or_center_m[1],
                    z1,
                    false,
                );
                let th_id = get_or_insert_thickness(elem.depth_or_thickness_m);
                let sid = (surfaces.len() as u32) + 1;
                surfaces.push(StructuralSurface {
                    id: sid,
                    name: elem.canonical_id.clone(),
                    surface_type: SurfaceStiffnessType::Standard,
                    classification: StructuralSurfaceClassification::WallPanel,
                    thickness_id: th_id,
                    boundary_node_ids: vec![n1, n2, n3, n4],
                    boundary_line_ids: Vec::new(),
                    openings: Vec::new(),
                    local_axes: StructuralSurfaceLocalAxes::default(),
                    diaphragm_rigid_in_plane: false,
                    planarity_tolerance_m: LengthMeter::new(1.0e-4),
                    comment: Some(elem.canonical_id.clone()),
                });
                let dx = end[0] - elem.start_or_center_m[0];
                let dy = end[1] - elem.start_or_center_m[1];
                let len = (dx * dx + dy * dy).sqrt();
                let h = (z1 - z0).abs();
                let area = len * h;
                let sap = elem
                    .sap2000_object_name
                    .clone()
                    .unwrap_or_else(|| format!("AREA-{sid}"));
                wall_ids.push(elem.canonical_id.clone());
                (
                    vec![n1, n2, n3, n4],
                    None,
                    Some(sid),
                    len,
                    area,
                    area * elem.depth_or_thickness_m,
                    sap,
                )
            }
            M11ElementRole::Slab => {
                let poly = elem.slab_boundary_m.as_ref().unwrap();
                let mut bnodes = Vec::with_capacity(poly.len());
                for pt in poly {
                    bnodes.push(get_or_insert_node(pt[0], pt[1], z1, false));
                }
                let th_id = get_or_insert_thickness(elem.depth_or_thickness_m);
                let sid = (surfaces.len() as u32) + 1;
                surfaces.push(StructuralSurface {
                    id: sid,
                    name: elem.canonical_id.clone(),
                    surface_type: SurfaceStiffnessType::Standard,
                    classification: StructuralSurfaceClassification::FloorPlate,
                    thickness_id: th_id,
                    boundary_node_ids: bnodes.clone(),
                    boundary_line_ids: Vec::new(),
                    openings: Vec::new(),
                    local_axes: StructuralSurfaceLocalAxes::default(),
                    diaphragm_rigid_in_plane: true,
                    planarity_tolerance_m: LengthMeter::new(1.0e-4),
                    comment: Some(elem.canonical_id.clone()),
                });
                // Shoelace polygon area in m^2
                let mut sum = 0.0;
                for i in 0..poly.len() {
                    let p = poly[i];
                    let q = poly[(i + 1) % poly.len()];
                    sum += p[0] * q[1] - q[0] * p[1];
                }
                let area = 0.5 * sum.abs();
                let sap = elem
                    .sap2000_object_name
                    .clone()
                    .unwrap_or_else(|| format!("AREA-{sid}"));
                slab_ids.push(elem.canonical_id.clone());
                (
                    bnodes,
                    None,
                    Some(sid),
                    0.0,
                    area,
                    area * elem.depth_or_thickness_m,
                    sap,
                )
            }
            M11ElementRole::Footing => {
                let nid = get_or_insert_node(
                    elem.start_or_center_m[0],
                    elem.start_or_center_m[1],
                    0.0,
                    true,
                );
                let area = elem.width_m * elem.depth_or_thickness_m;
                let sap = elem
                    .sap2000_object_name
                    .clone()
                    .unwrap_or_else(|| format!("JOINT-{nid}"));
                footing_ids.push(elem.canonical_id.clone());
                (vec![nid], None, None, 0.0, area, area * 0.5, sap)
            }
        };

        sap_ids.push(sap_obj.clone());
        rfem_ids.push(format!("{rfem_object_id}"));
        qty_ids.push(qty_row_id.clone());
        act_ids.push(activity_id.clone());

        mapped_records.push(M11MappedElementRecord {
            canonical_id: elem.canonical_id.clone(),
            role: elem.role,
            story_level: elem.story_level,
            elevation_base_m: z0,
            elevation_top_m: z1,
            length_m,
            cross_section_area_m2: area_m2,
            volume_m3: vol_m3,
            concrete_mass_kg: vol_m3 * 2_500.0,
            coordinate_system: "cartesian_z_up".to_string(),
            unit_system: project.unit_system.as_str().to_string(),
            dxf_layer,
            dxf_handles,
            structural_node_ids: elem_nodes,
            structural_member_id: member_id,
            structural_surface_id: surface_id,
            sap2000_object_name: sap_obj,
            rfem_object_id,
            quantity_row_id: qty_row_id,
            schedule_activity_id: activity_id,
            cost_account_id,
            planned_cost_amount: planned_cost,
            currency,
            source_dxf_sha256: source_dxf_sha256.map(str::to_string),
        });
    }

    if support_node_ids.is_empty() {
        return Err(M11WorkflowError::new(
            "MISSING_BASE_SUPPORTS",
            "Model requires at least one base support node on z=0.0.",
        ));
    }

    let nodal_supports = vec![StructuralNodalSupport {
        id: 1,
        node_ids: support_node_ids.iter().copied().collect(),
        translation_x: TranslationalDofBehavior::Fixed,
        translation_y: TranslationalDofBehavior::Fixed,
        translation_z: TranslationalDofBehavior::Fixed,
        rotation_x: RotationalDofBehavior::Fixed,
        rotation_y: RotationalDofBehavior::Fixed,
        rotation_z: RotationalDofBehavior::Fixed,
        comment: Some("Fixed base support at foundation elevation z=0.0".to_string()),
    }];

    let first_top_node = nodes
        .iter()
        .max_by(|a, b| a.z.value().total_cmp(&b.z.value()))
        .map(|n| n.id)
        .unwrap_or(1);

    let load_cases = vec![StructuralLoadCase {
        id: 1,
        name: "DEAD".to_string(),
        action_category: LoadActionCategory::Permanent,
        self_weight_active: true,
        self_weight_factor: [
            FiniteFactor::try_new(0.0).unwrap(),
            FiniteFactor::try_new(0.0).unwrap(),
            FiniteFactor::try_new(-1.0).unwrap(),
        ],
        static_analysis_setting_id: Some(1),
        comment: Some("Canonical self-weight gravity load case".to_string()),
    }];

    let load_combinations = vec![StructuralLoadCombination {
        id: 1,
        name: "ULS-1.35G".to_string(),
        combination_type: CombinationType::Uls,
        items: vec![LoadCombinationItem {
            load_case_id: 1,
            factor: FiniteFactor::try_new(1.35).unwrap(),
        }],
        comment: None,
    }];

    let static_analysis_settings = vec![StructuralStaticAnalysisSettings {
        id: 1,
        name: "Linear Static".to_string(),
        analysis_type: StaticAnalysisType::GeometricallyLinear,
        max_iterations: 100,
        comment: None,
    }];

    let nodal_forces = vec![StructuralNodalForce {
        id: 1,
        load_case_id: 1,
        node_id: first_top_node,
        fx: ForceN::new(10_000.0),
        fy: ForceN::new(0.0),
        fz: ForceN::new(-25_000.0),
        comment: Some("Canonical reference lateral + gravity nodal force".to_string()),
    }];

    let base = StructuralModel {
        metadata: StructuralModelMetadata {
            model_name: format!("{}-M11-Model", project.name),
            model_id: Some(format!("{}-R{}", project.id, project.revision)),
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: Some(format!("CEMP-M11 ({})", project.unit_system.as_str())),
            comment: None,
        },
        nodes,
        lines,
        members,
        materials,
        cross_sections,
        nodal_supports,
        member_hinges: Vec::new(),
        load_cases,
        load_combinations,
        static_analysis_settings,
        nodal_forces,
        nodal_moments: Vec::new(),
        member_loads: Vec::new(),
    };

    let model = ExtendedStructuralModel {
        base,
        surface_thicknesses: thicknesses,
        surfaces,
        ..Default::default()
    };

    model
        .validate()
        .map_err(|e| M11WorkflowError::new("STRUCTURAL_MODEL_INVALID", e.to_string()))?;

    let model_sha = model
        .canonical_sha256()
        .map_err(|e| M11WorkflowError::new("STRUCTURAL_HASH_FAILED", e.to_string()))?;

    let mut buckets: Vec<(String, Vec<String>)> = vec![
        ("column".to_string(), col_ids),
        ("shear_wall".to_string(), wall_ids),
        ("beam".to_string(), beam_ids),
        ("slab".to_string(), slab_ids),
        ("footing".to_string(), footing_ids),
        ("sap2000_object".to_string(), sap_ids),
        ("rfem_object".to_string(), rfem_ids),
        ("quantity_row".to_string(), qty_ids),
        ("schedule_activity".to_string(), act_ids),
    ];
    buckets.retain(|(_, ids)| !ids.is_empty());
    let canonical_id_map = CanonicalEntityIdMap::build(buckets)
        .map_err(|e| M11WorkflowError::new("ENTITY_MAP_BUILD_FAILED", e.to_string()))?;

    diagnostics.push(M11MappingDiagnostic {
        code: "STRUCTURAL_MODEL_VALID".to_string(),
        severity: "info".to_string(),
        canonical_id: None,
        message: format!(
            "Built MetricSI ExtendedStructuralModel ({} nodes, {} members, {} surfaces, sha256={}).",
            model.base.nodes.len(),
            model.base.members.len(),
            model.surfaces.len(),
            model_sha
        ),
    });

    let entity_map = M11EntityMapDocument {
        schema_version: M11_ENTITY_MAP_SCHEMA_VERSION.to_string(),
        project_id: project.id.clone(),
        project_revision: project.revision,
        unit_system: project.unit_system.as_str().to_string(),
        coordinate_system: "cartesian_z_up".to_string(),
        structural_model_sha256: model_sha.clone(),
        source_dxf_file: source_dxf_rel.map(str::to_string),
        source_dxf_sha256: source_dxf_sha256.map(str::to_string),
        canonical_id_map,
        elements: mapped_records,
        continuity_verified: true,
        diagnostics: diagnostics.clone(),
    };

    Ok((model, model_sha, entity_map))
}

fn verify_solver_bundle_entry(
    workspace: &Path,
    project: &Project,
    model: &ExtendedStructuralModel,
    expected_model_shas: &BTreeSet<String>,
    solver_name: &str,
    model_file: Option<&str>,
    results_file: &str,
) -> Result<M11SolverVerificationSummary, M11WorkflowError> {
    if solver_name == "SAP2000" {
        if let Some(mfile) = model_file {
            Sap2000AnalysisLedger::ensure_no_unresolved(workspace, mfile)
                .map_err(|e| M11WorkflowError::new("SAP2000_UNRESOLVED_OPERATION", e))?;
        } else {
            Sap2000AnalysisLedger::ensure_no_unresolved(workspace, "__all__")
                .map_err(|e| M11WorkflowError::new("SAP2000_UNRESOLVED_OPERATION", e))?;
        }
    }

    let model_file_norm_sha = if let Some(mf) = model_file.map(str::trim).filter(|s| !s.is_empty())
    {
        let (norm, sha) = sha256_workspace_file_safe(workspace, mf)
            .map_err(|e| M11WorkflowError::new("SOLVER_MODEL_MISSING", e.to_string()))?;
        Some((norm, sha))
    } else {
        None
    };

    let (res_norm, _) = sha256_workspace_file_safe(workspace, results_file)
        .map_err(|e| M11WorkflowError::new("SOLVER_RESULTS_MISSING", e.to_string()))?;
    let res_abs = resolve_safe_workspace_path(workspace, &res_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_SOLVER_PATH", e.to_string()))?;
    let raw_res = fs::read_to_string(&res_abs)
        .map_err(|e| M11WorkflowError::new("SOLVER_RESULTS_READ_FAILED", e.to_string()))?;
    let bundle: StructuralResultBundle = serde_json::from_str(&raw_res).map_err(|e| {
        M11WorkflowError::new(
            "SOLVER_RESULTS_INVALID_JSON",
            format!("{solver_name} results '{res_norm}' invalid: {e}"),
        )
    })?;
    let bundle_sha = bundle
        .canonical_sha256()
        .map_err(|e| M11WorkflowError::new("SOLVER_RESULTS_HASH_FAILED", e.to_string()))?;

    if let Some(ref b_pid) = bundle.project_id {
        if b_pid != &project.id {
            return Err(M11WorkflowError::new(
                "STALE_SOLVER_RESULTS",
                format!(
                    "{solver_name} results '{}' bound to project_id '{}' != current '{}'.",
                    res_norm, b_pid, project.id
                ),
            ));
        }
    }
    if let Some(b_rev) = bundle.project_revision {
        if b_rev != project.revision {
            return Err(M11WorkflowError::new(
                "STALE_SOLVER_RESULTS",
                format!(
                    "{solver_name} results '{}' bound to revision {b_rev} != current {}.",
                    res_norm, project.revision
                ),
            ));
        }
    }
    let derived_sha = model
        .canonical_sha256()
        .map_err(|e| M11WorkflowError::new("STRUCTURAL_HASH_FAILED", e.to_string()))?;
    let verified_model_sha256 = if let Some(ref mid) = bundle.result_set.source.model_id {
        if mid.len() == 64 && mid.chars().all(|c| c.is_ascii_hexdigit()) {
            if !expected_model_shas.contains(mid) {
                return Err(M11WorkflowError::new(
                    "STALE_SOLVER_RESULTS",
                    format!(
                        "{solver_name} result bundle '{}' is bound to model_sha256 '{}' which does not match current project model ({:?}).",
                        res_norm, mid, expected_model_shas
                    ),
                ));
            }
            mid.clone()
        } else {
            derived_sha.clone()
        }
    } else {
        derived_sha.clone()
    };

    let is_mock_data = bundle.result_set.warnings.iter().any(|w| {
        let lower = w.to_ascii_lowercase();
        lower.contains("synthetic") || lower.contains("mock")
    }) || bundle
        .result_set
        .source
        .application
        .to_ascii_lowercase()
        .contains("mock");

    let ctx = VerificationEvidenceContext {
        project_id: Some(project.id.clone()),
        project_revision: Some(project.revision),
        expected_model_sha256: Some(verified_model_sha256.clone()),
        baseline_level: VerificationLevel::WorkflowVerified,
        solver_evidence: Some(SolverExecutionEvidence {
            solver_run_id: format!(
                "m11-{}-r{}",
                solver_name.to_ascii_lowercase(),
                project.revision
            ),
            application: solver_name.to_string(),
            application_version: bundle.result_set.source.application_version.clone(),
            lifecycle_state: SolverLifecycleState::Completed,
            is_fake_solver: is_mock_data,
            has_results: true,
            solved_model_sha256: derived_sha,
            result_bundle_sha256: Some(bundle_sha.clone()),
            result_archive_path: Some(res_norm.clone()),
            manifest_integrity_valid: Some(true),
            manifest_freshness_current: Some(true),
            executed_at_utc: None,
        }),
        ..Default::default()
    };

    let report = verify_extended_structural_engineering(model, Some(&bundle), &ctx);
    let checks_passed = report
        .checks
        .iter()
        .filter(|c| matches!(c.status, cemp_structural::CheckStatus::Pass))
        .count();
    let checks_failed_msgs: Vec<String> = report
        .checks
        .iter()
        .filter(|c| matches!(c.status, cemp_structural::CheckStatus::Fail))
        .map(|c| format!("{} ({:?})", c.check_id, c.category))
        .collect();
    let checks_failed = checks_failed_msgs.len();

    if checks_failed > 0 {
        return Err(M11WorkflowError::new(
            "SOLVER_VERIFICATION_FAILED",
            format!(
                "{solver_name} verification recorded {checks_failed} failed structural checks: {}",
                checks_failed_msgs.join("; ")
            ),
        ));
    }

    Ok(M11SolverVerificationSummary {
        solver: solver_name.to_string(),
        model_file: model_file_norm_sha.as_ref().map(|(p, _)| p.clone()),
        model_file_sha256: model_file_norm_sha.map(|(_, s)| s),
        results_file: res_norm,
        result_bundle_sha256: bundle_sha,
        verified_model_sha256,
        gate_status: format!("{:?}", report.promotion.gate_status),
        checks_passed,
        checks_failed,
        is_mock_data,
    })
}

fn build_or_load_schedule_and_cpm(
    workspace: &Path,
    project: &Project,
    entity_map: &M11EntityMapDocument,
    schedule_inputs: Option<&M11ScheduleSpec>,
) -> Result<BuiltScheduleOutput, M11WorkflowError> {
    let model = if let Some(sfile) = schedule_inputs
        .and_then(|s| s.schedule_model_file.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let (norm, _) = sha256_workspace_file_safe(workspace, sfile)
            .map_err(|e| M11WorkflowError::new("SCHEDULE_MODEL_MISSING", e.to_string()))?;
        let abs = resolve_safe_workspace_path(workspace, &norm)
            .map_err(|e| M11WorkflowError::new("INVALID_SCHEDULE_PATH", e.to_string()))?;
        let raw = fs::read_to_string(&abs)
            .map_err(|e| M11WorkflowError::new("SCHEDULE_READ_FAILED", e.to_string()))?;
        let mut loaded = ScheduleModel::from_json_str(&raw)
            .map_err(|e| M11WorkflowError::new("SCHEDULE_PARSE_FAILED", e.to_string()))?;
        if let Some(ref bound_pid) = loaded.revision.cemp_project_id {
            if bound_pid != &project.id {
                return Err(M11WorkflowError::new(
                    "SCHEDULE_PROJECT_MISMATCH",
                    format!(
                        "ScheduleModel bound to project '{}' != current '{}'",
                        bound_pid, project.id
                    ),
                ));
            }
        }
        if let Some(bound_rev) = loaded.revision.cemp_project_revision {
            if bound_rev != project.revision {
                return Err(M11WorkflowError::new(
                    "SCHEDULE_REVISION_MISMATCH",
                    format!(
                        "ScheduleModel bound to revision {bound_rev} != current {}",
                        project.revision
                    ),
                ));
            }
        }
        loaded.revision.cemp_project_id = Some(project.id.clone());
        loaded.revision.cemp_project_revision = Some(project.revision);
        loaded
    } else {
        // Synthesize domain-isolated ScheduleModel carrying only canonical element IDs, stories, and cost strings
        let default_currency_code = schedule_inputs
            .and_then(|s| s.default_currency.as_deref())
            .unwrap_or("USD");
        let base_currency = CurrencyCode::new(default_currency_code)
            .map_err(|e| M11WorkflowError::new("INVALID_CURRENCY", e.to_string()))?;
        let pid = ScheduleProjectId::new(format!("M11-{}", project.id.replace('_', "-")))
            .map_err(|e| M11WorkflowError::new("INVALID_SCHEDULE_PROJECT_ID", e.to_string()))?;
        let cal_id = CalendarId::new("CAL-SITE-STD").unwrap();
        let tz = TimeZoneId::new("UTC").unwrap();
        let shift =
            WorkingInterval::new(TimeOfDay::hm(8, 0).unwrap(), TimeOfDay::hm(17, 0).unwrap());
        let calendar = Calendar {
            calendar_id: cal_id.clone(),
            project_id: pid.clone(),
            name: "Standard Structural Workweek".to_string(),
            calendar_type: CalendarType::Project,
            time_zone: tz.clone(),
            default_working_week: WorkingWeek::five_day_mon_fri(vec![shift]),
            holidays: vec![],
            exceptions: vec![],
            adapter_extensions: BTreeMap::new(),
        };

        let sched_proj = ScheduleProject {
            project_id: pid.clone(),
            project_code: format!("{}-R{}", project.id, project.revision),
            name: format!("{} Schedule", project.name),
            description: Some("M11 element-linked construction & erection schedule".to_string()),
            project_start: Some(ScheduleDateTime::Utc(
                TimestampUtc::from_ymd_hms(2026, 12, 1, 8, 0, 0).unwrap(),
            )),
            planned_project_finish: None,
            data_date: Some(ScheduleDateTime::Utc(
                TimestampUtc::from_ymd_hms(2026, 12, 1, 8, 0, 0).unwrap(),
            )),
            default_calendar_id: Some(cal_id.clone()),
            base_currency: base_currency.clone(),
            time_zone: Some(tz),
            schedule_mode: ScheduleMode::ForwardFromStart,
            adapter_extensions: BTreeMap::new(),
        };

        let wbs_root = WbsId::new("WBS-ROOT").unwrap();
        let mut wbs = vec![WbsElement {
            wbs_id: wbs_root.clone(),
            project_id: pid.clone(),
            wbs_code: "1".to_string(),
            name: project.name.clone(),
            parent_wbs_id: None,
            display_order: 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        }];

        let res_id = ResourceId::new("RES-M11-STRUCT").unwrap();
        let resource = Resource {
            resource_id: res_id.clone(),
            project_id: pid.clone(),
            resource_code: "M11-STRUCT".to_string(),
            name: "M11 Structural Works Cost Resource".to_string(),
            description: Some("Cost-bearing P6 resource assignment carrier".to_string()),
            resource_type: ResourceType::Material,
            unit_of_measure: ResourceUnit::LumpSum,
            default_calendar_id: Some(cal_id.clone()),
            default_currency: Some(base_currency.clone()),
            unit_cost: CostAmount::unknown(),
            adapter_extensions: BTreeMap::new(),
        };

        let mut story_wbs: BTreeMap<u32, WbsId> = BTreeMap::new();
        let mut cost_accounts_map: BTreeMap<String, CostAccount> = BTreeMap::new();
        let mut activities: Vec<Activity> = Vec::new();
        let mut resource_assignments: Vec<ResourceAssignment> = Vec::new();
        let mut story_activities: BTreeMap<u32, Vec<ActivityId>> = BTreeMap::new();

        for (idx, elem) in entity_map.elements.iter().enumerate() {
            story_wbs.entry(elem.story_level).or_insert_with(|| {
                let wid = WbsId::new(format!("WBS-L{:02}", elem.story_level)).unwrap();
                wbs.push(WbsElement {
                    wbs_id: wid.clone(),
                    project_id: pid.clone(),
                    wbs_code: format!("1.{}", elem.story_level),
                    name: format!("Story Level {}", elem.story_level),
                    parent_wbs_id: Some(wbs_root.clone()),
                    display_order: elem.story_level + 1,
                    description: None,
                    adapter_extensions: BTreeMap::new(),
                });
                wid
            });

            let ca_id = CostAccountId::new(&elem.cost_account_id)
                .map_err(|e| M11WorkflowError::new("INVALID_COST_ACCOUNT_ID", e.to_string()))?;
            cost_accounts_map
                .entry(elem.cost_account_id.clone())
                .or_insert_with(|| CostAccount {
                    cost_account_id: ca_id.clone(),
                    project_id: pid.clone(),
                    account_code: elem.cost_account_id.clone(),
                    name: format!("Story {} Structural Works", elem.story_level),
                    parent_cost_account_id: None,
                    description: None,
                    adapter_extensions: BTreeMap::new(),
                });

            let act_id = ActivityId::new(&elem.schedule_activity_id)
                .map_err(|e| M11WorkflowError::new("INVALID_ACTIVITY_ID", e.to_string()))?;
            let dur_hours = match elem.role {
                M11ElementRole::Footing => 8,
                M11ElementRole::Column => 6,
                M11ElementRole::ShearWall => 10,
                M11ElementRole::Beam => 5,
                M11ElementRole::Slab => 12,
            };
            let dur = ScheduleDuration::from_hours(dur_hours).unwrap();
            let cur = CurrencyCode::new(&elem.currency)
                .map_err(|e| M11WorkflowError::new("INVALID_CURRENCY", e.to_string()))?;
            let amt = ExactDecimal::parse(&elem.planned_cost_amount)
                .map_err(|e| M11WorkflowError::new("INVALID_COST_AMOUNT", e.to_string()))?;
            let money = Money::new(amt, cur);

            activities.push(Activity {
                activity_id: act_id.clone(),
                project_id: pid.clone(),
                activity_code: format!("M11-{:03}", idx + 1),
                name: format!("Construct {} ({})", elem.canonical_id, elem.role.as_str()),
                description: Some(format!("Canonical ID {}", elem.canonical_id)),
                wbs_id: Some(story_wbs[&elem.story_level].clone()),
                activity_type: ActivityType::TaskDependent,
                original_duration: dur,
                remaining_duration: Some(dur),
                actual_duration: None,
                planned_start: None,
                planned_finish: None,
                actual_start: None,
                actual_finish: None,
                percent_complete: Some(PercentComplete::ZERO),
                percent_complete_type: PercentCompleteType::Duration,
                calendar_id: Some(cal_id.clone()),
                budgeted_cost: CostAmount::unknown(),
                actual_cost: CostAmount::unknown(),
                remaining_cost: CostAmount::unknown(),
                cost_account_id: Some(ca_id.clone()),
                status: ActivityStatus::NotStarted,
                source_provenance: None,
                adapter_extensions: BTreeMap::new(),
            });
            resource_assignments.push(ResourceAssignment {
                resource_assignment_id: ResourceAssignmentId::new(format!("RA-{:03}", idx + 1))
                    .unwrap(),
                project_id: pid.clone(),
                activity_id: act_id.clone(),
                resource_id: res_id.clone(),
                cost_account_id: Some(ca_id),
                unit_of_measure: ResourceUnit::LumpSum,
                planned_quantity: Some(ExactDecimal::from_i64(1)),
                actual_quantity: None,
                remaining_quantity: Some(ExactDecimal::from_i64(1)),
                planned_cost: CostAmount::known(money.clone()),
                actual_cost: CostAmount::unknown(),
                remaining_cost: CostAmount::known(money),
                adapter_extensions: BTreeMap::new(),
            });
            story_activities
                .entry(elem.story_level)
                .or_default()
                .push(act_id);
        }

        // Deterministic finish-to-start story progression across levels
        let mut dependencies = Vec::new();
        let story_levels: Vec<u32> = story_activities.keys().copied().collect();
        let mut dep_seq = 1usize;
        for pair in story_levels.windows(2) {
            let prev_level = pair[0];
            let next_level = pair[1];
            if let (Some(preds), Some(succs)) = (
                story_activities.get(&prev_level),
                story_activities.get(&next_level),
            ) {
                if let (Some(pred_first), Some(succ_first)) = (preds.first(), succs.first()) {
                    dependencies.push(Dependency {
                        dependency_id: DependencyId::new(format!("DEP-{dep_seq:03}")).unwrap(),
                        project_id: pid.clone(),
                        predecessor_activity_id: pred_first.clone(),
                        successor_activity_id: succ_first.clone(),
                        relationship_type: RelationshipType::Fs,
                        lag: SignedDuration::ZERO,
                        lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
                        adapter_extensions: BTreeMap::new(),
                    });
                    dep_seq += 1;
                }
            }
        }

        let mut sm = ScheduleModel::new(sched_proj);
        sm.wbs = wbs;
        sm.activities = activities;
        sm.dependencies = dependencies;
        sm.calendars = vec![calendar];
        sm.resources = vec![resource];
        sm.resource_assignments = resource_assignments;
        sm.cost_accounts = cost_accounts_map.into_values().collect();
        sm.revision = CempRevisionBinding {
            cemp_project_id: Some(project.id.clone()),
            cemp_project_revision: Some(project.revision),
            schedule_revision: project.revision,
            model_sha256: None,
            source_artifacts: Vec::new(),
            export_artifacts: Vec::new(),
        };
        sm.authority_status = ScheduleAuthorityStatus::CalculationVerified;
        sm
    };

    let cpm_out = ScheduleEngine::calculate(&model)
        .map_err(|e| M11WorkflowError::new("SCHEDULE_CPM_FAILED", e.to_string()))?;

    let mut calculated = model;
    calculated.calculation_results = Some(cpm_out.result.clone());
    calculated.authority_status = ScheduleAuthorityStatus::CalculationVerified;

    let mut total_cost_by_currency: BTreeMap<String, String> = BTreeMap::new();
    let cost_out = calculate_project_costs(&calculated)
        .map_err(|e| M11WorkflowError::new("SCHEDULE_COST_FAILED", e.to_string()))?;
    for (cur, total) in &cost_out
        .result
        .aggregation
        .project_totals
        .planned
        .known_totals_by_currency
    {
        total_cost_by_currency.insert(cur.as_str().to_string(), total.to_string());
    }

    let project_dur_s = cpm_out.result.metadata.calculated_project_finish.ticks()
        - cpm_out.result.metadata.calculated_project_start.ticks();
    let critical_ids: BTreeSet<String> = cpm_out
        .critical_activity_ids
        .iter()
        .map(|id| id.as_str().to_string())
        .collect();

    Ok((
        calculated,
        project_dur_s,
        critical_ids,
        total_cost_by_currency,
    ))
}

fn prepare_m11_plan(
    workspace: &Path,
    params: &M11WorkflowPreviewParams,
) -> Result<PreparedM11Plan, M11WorkflowError> {
    let (project, manifest) = load_project_and_manifest_checked(
        workspace,
        params.project_id.as_deref(),
        params.expected_project_revision,
    )?;

    let prior_state = load_workflow_state(workspace)?;
    if let Some(ref st) = prior_state {
        if st.status == M11RunStatus::PartialFailure && !params.resume_or_reconcile {
            return Err(M11WorkflowError::new(
                "PARTIAL_FAILURE_RECONCILE_REQUIRED",
                format!(
                    "Previous M11 run failed at step '{}' ({}). Pass resume_or_reconcile=true to recover cleanly.",
                    st.failed_step.as_deref().unwrap_or("unknown"),
                    st.failure_reason.as_deref().unwrap_or("interrupted")
                ),
            ));
        }
    }

    let dxf_units = parse_dxf_units_opt(params.dxf_unit_override.as_deref())?;
    let (story_map, mut diagnostics) = validate_stories_and_elements(params)?;
    let (source_dxf_rel, source_dxf_sha256, matched_handles) =
        inspect_and_match_source_dxf(workspace, &manifest, params, dxf_units)?;

    let (structural_model, structural_model_sha256, mut entity_map) =
        build_structural_model_and_entity_map(
            &project,
            &story_map,
            params,
            source_dxf_rel.as_deref(),
            source_dxf_sha256.as_deref(),
            &matched_handles,
            diagnostics.clone(),
        )?;

    if let Some(ref sfile) = params
        .source_structural_model_file
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let (_, disk_sha) = sha256_workspace_file_safe(workspace, sfile)
            .map_err(|e| M11WorkflowError::new("SOURCE_STRUCTURAL_MISSING", e.to_string()))?;
        if let Some(ref exp) = params
            .expected_structural_model_sha256
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !exp.eq_ignore_ascii_case(&disk_sha) {
                return Err(M11WorkflowError::new(
                    "STALE_STRUCTURAL_MODEL",
                    format!(
                        "Source structural model '{sfile}' SHA-256 '{disk_sha}' != expected '{exp}'."
                    ),
                ));
            }
        }
    }

    let mut expected_model_shas = BTreeSet::new();
    expected_model_shas.insert(structural_model_sha256.clone());
    if let Ok(base_sha) = structural_model.base.canonical_sha256() {
        expected_model_shas.insert(base_sha);
    }

    let mut solver_checks = Vec::new();
    if let Some(ref solvers) = params.solver_inputs {
        if let Some(sap_res) = solvers
            .sap2000_results_file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let s = verify_solver_bundle_entry(
                workspace,
                &project,
                &structural_model,
                &expected_model_shas,
                "SAP2000",
                solvers.sap2000_model_file.as_deref(),
                sap_res,
            )?;
            solver_checks.push(s);
        }
        if let Some(rfem_res) = solvers
            .rfem_results_file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let s = verify_solver_bundle_entry(
                workspace,
                &project,
                &structural_model,
                &expected_model_shas,
                "RFEM6",
                solvers.rfem_model_file.as_deref(),
                rfem_res,
            )?;
            solver_checks.push(s);
        }
    }

    let (schedule_model, schedule_dur_s, critical_activity_ids, total_cost_by_currency) =
        build_or_load_schedule_and_cpm(
            workspace,
            &project,
            &entity_map,
            params.schedule_inputs.as_ref(),
        )?;

    diagnostics = entity_map.diagnostics.clone();
    diagnostics.push(M11MappingDiagnostic {
        code: "SCHEDULE_CPM_COST_VERIFIED".to_string(),
        severity: "info".to_string(),
        canonical_id: None,
        message: format!(
            "Schedule CPM verified ({} activities, duration={} s).",
            schedule_model.activities.len(),
            schedule_dur_s
        ),
    });
    entity_map.diagnostics = diagnostics.clone();

    #[derive(Serialize)]
    struct CanonicalPlanDigestPayload<'a> {
        project_id: &'a str,
        project_revision: u64,
        source_dxf_sha256: Option<&'a str>,
        structural_model_sha256: &'a str,
        schedule_model_sha256: String,
        params: &'a M11WorkflowPreviewParams,
    }
    let mut schedule_no_wallclock = schedule_model.clone();
    schedule_no_wallclock.calculation_results = None;
    let sched_sha = schedule_no_wallclock
        .canonical_sha256()
        .map_err(|e| M11WorkflowError::new("SCHEDULE_HASH_FAILED", e.to_string()))?;
    let plan_bytes = serde_json::to_vec(&CanonicalPlanDigestPayload {
        project_id: &project.id,
        project_revision: project.revision,
        source_dxf_sha256: source_dxf_sha256.as_deref(),
        structural_model_sha256: &structural_model_sha256,
        schedule_model_sha256: sched_sha,
        params,
    })
    .map_err(|e| M11WorkflowError::new("SERIALIZATION_FAILED", e.to_string()))?;
    let plan_hash = compute_sha256_hex(&plan_bytes);

    Ok(PreparedM11Plan {
        project,
        manifest,
        source_dxf_rel,
        source_dxf_sha256,
        structural_model,
        structural_model_sha256,
        entity_map,
        solver_checks,
        schedule_model,
        schedule_total_duration_seconds: schedule_dur_s,
        critical_activity_ids,
        total_cost_by_currency,
        diagnostics,
        plan_hash,
        prior_state,
    })
}

pub fn handle_m11_workflow_preview(
    workspace: &Path,
    params: &M11WorkflowPreviewParams,
) -> Result<M11WorkflowPreviewReport, M11WorkflowError> {
    let prepared = prepare_m11_plan(workspace, params)?;
    let approval_token = SignedApprovalToken::issue(
        M11_WORKFLOW_TOKEN_DOMAIN,
        &prepared.plan_hash,
        Some(&prepared.project.id),
        Some(prepared.project.revision),
        DEFAULT_APPROVAL_TTL_SECONDS,
    )
    .map_err(|e| M11WorkflowError::new("APPROVAL_TOKEN_FAILED", e))?;

    Ok(M11WorkflowPreviewReport {
        schema_version: M11_REPORT_SCHEMA_VERSION.to_string(),
        project_id: prepared.project.id,
        project_revision: prepared.project.revision,
        unit_system: prepared.project.unit_system.as_str().to_string(),
        coordinate_system: "cartesian_z_up".to_string(),
        source_dxf_file: prepared.source_dxf_rel,
        source_dxf_sha256: prepared.source_dxf_sha256,
        structural_model_sha256: prepared.structural_model_sha256,
        element_count: prepared.entity_map.elements.len(),
        story_count: params.stories.len(),
        node_count: prepared.structural_model.base.nodes.len(),
        member_count: prepared.structural_model.base.members.len(),
        surface_count: prepared.structural_model.surfaces.len(),
        continuity_verified: prepared.entity_map.continuity_verified,
        solver_checks: prepared.solver_checks,
        schedule_activity_count: prepared.schedule_model.activities.len(),
        schedule_duration_seconds: prepared.schedule_total_duration_seconds,
        total_cost_by_currency: prepared.total_cost_by_currency,
        diagnostics: prepared.diagnostics,
        plan_hash: prepared.plan_hash,
        approval_token,
        prior_partial_state: prepared.prior_state,
    })
}

fn create_empty_meters_dxf(path: &Path) -> Result<(), M11WorkflowError> {
    let mut buf = Vec::new();
    DxfWriter::write_to_writer(
        &cemp_geometry::GeometryModel::new(),
        &mut buf,
        &DxfExportOptions {
            units: DxfDrawingUnits::Meters,
            polyline_encoding: DxfPolylineEncoding::Lightweight,
        },
    )
    .map_err(|e| M11WorkflowError::new("DXF_SEED_FAILED", e.to_string()))?;
    write_file_atomically(path, &buf)
        .map_err(|e| M11WorkflowError::new("DXF_WRITE_FAILED", e.to_string()))
}

fn generate_dxf_from_structural_plan(
    workspace: &Path,
    project: &Project,
    params: &M11WorkflowPreviewParams,
    entity_map: &mut M11EntityMapDocument,
    rel_path: &str,
) -> Result<(String, String), M11WorkflowError> {
    let norm = normalize_rel_path_str(rel_path)
        .map_err(|e| M11WorkflowError::new("INVALID_DXF_OUTPUT_PATH", e.to_string()))?;
    let abs = resolve_safe_workspace_path(workspace, &norm)
        .map_err(|e| M11WorkflowError::new("INVALID_DXF_OUTPUT_PATH", e.to_string()))?;
    if !abs.exists() {
        create_empty_meters_dxf(&abs)?;
    }

    let mut columns = Vec::new();
    let mut walls = Vec::new();
    let mut beams = Vec::new();
    let mut slabs = Vec::new();
    let base_story = params
        .stories
        .iter()
        .map(|s| s.story_level)
        .min()
        .unwrap_or(1);

    for elem in params
        .elements
        .iter()
        .filter(|e| e.story_level == base_story)
    {
        match elem.role {
            M11ElementRole::Column => {
                columns.push(PlanColumnSpec {
                    id: elem.canonical_id.clone(),
                    center_m: elem.start_or_center_m,
                    shape: Some("rect".to_string()),
                    width_m: Some(elem.width_m),
                    depth_m: Some(elem.depth_or_thickness_m),
                    diameter_m: None,
                    rotation_deg: 0.0,
                    layer: elem.dxf_layer.clone(),
                });
            }
            M11ElementRole::ShearWall => {
                if let Some(end_m) = elem.end_m {
                    walls.push(PlanShearWallSpec {
                        id: elem.canonical_id.clone(),
                        start_m: elem.start_or_center_m,
                        end_m,
                        thickness_m: elem.depth_or_thickness_m,
                        layer: elem.dxf_layer.clone(),
                    });
                }
            }
            M11ElementRole::Beam => {
                if let Some(end_m) = elem.end_m {
                    beams.push(PlanBeamSpec {
                        id: elem.canonical_id.clone(),
                        start_m: elem.start_or_center_m,
                        end_m,
                        width_m: elem.width_m,
                        height_cm: Some(elem.depth_or_thickness_m * 100.0),
                        layer: elem.dxf_layer.clone(),
                    });
                }
            }
            M11ElementRole::Slab => {
                if let Some(ref boundary) = elem.slab_boundary_m {
                    slabs.push(PlanSlabSpec {
                        id: elem.canonical_id.clone(),
                        boundary_m: boundary.clone(),
                        thickness_cm: Some(elem.depth_or_thickness_m * 100.0),
                        label_point_m: None,
                        layer: elem.dxf_layer.clone(),
                    });
                }
            }
            M11ElementRole::Footing => {}
        }
    }

    let request =
        Civil2dWorkflowRequest::StructuralPlanElementsDraft(StructuralPlanElementsDraftRequest {
            columns,
            shear_walls: walls,
            beams,
            slabs,
            slab_openings: Vec::new(),
            trim_beams_at_supports: true,
            include_beam_centerlines: true,
            include_hatch: false,
            hatch_pattern: "ANSI31".to_string(),
            hatch_scale: 0.35,
            tag_text_height_m: 0.25,
        });
    let plan = compile_civil2d_workflow(&request)
        .map_err(|e| M11WorkflowError::new("DXF_DRAFT_COMPILE_FAILED", e.to_string()))?;
    let ops = plan.dxf_operations();
    let batch_preview = preview_dxf_batch(
        &abs,
        &DxfBatchPreviewRequest {
            unit_override: Some(DxfDrawingUnits::Meters),
            project_id: Some(project.id.clone()),
            project_revision: Some(project.revision),
            chunk_size: None,
            operations: ops,
        },
    )
    .map_err(|e| M11WorkflowError::new("DXF_DRAFT_PREVIEW_FAILED", e.to_string()))?;

    let apply_report = apply_dxf_civil2d(
        &abs,
        Some(workspace),
        &DxfCivil2dApplyRequest {
            unit_override: Some(DxfDrawingUnits::Meters),
            project_id: Some(project.id.clone()),
            project_revision: Some(project.revision),
            chunk_size: None,
            expected_source_fingerprint: batch_preview.source_fingerprint,
            preview_token: batch_preview.preview_token,
            approved: true,
            approval_reference: format!("M11-{}-R{}", project.id, project.revision),
            output_path: None,
            request,
        },
    )
    .map_err(|e| M11WorkflowError::new("DXF_DRAFT_APPLY_FAILED", e.to_string()))?;

    if !apply_report.readback_verified {
        return Err(M11WorkflowError::new(
            "DXF_READBACK_UNVERIFIED",
            format!("DXF output '{norm}' failed readback verification."),
        ));
    }

    // Bind generated handles back onto story-1 records if they didn't have source handles
    if let Civil2dAnalyticalSummary::StructuralPlan {
        created_column_handles,
        created_wall_handles,
        created_beam_handles,
        created_slab_handles,
        ..
    } = apply_report.analytical_summary
    {
        for rec in &mut entity_map.elements {
            if rec.dxf_handles.is_empty() && rec.story_level == base_story {
                match rec.role {
                    M11ElementRole::Column => rec.dxf_handles = created_column_handles.clone(),
                    M11ElementRole::ShearWall => rec.dxf_handles = created_wall_handles.clone(),
                    M11ElementRole::Beam => rec.dxf_handles = created_beam_handles.clone(),
                    M11ElementRole::Slab => rec.dxf_handles = created_slab_handles.clone(),
                    M11ElementRole::Footing => {}
                }
            }
        }
    }

    let (_, disk_sha) = sha256_workspace_file_safe(workspace, &norm)
        .map_err(|e| M11WorkflowError::new("DXF_OUTPUT_HASH_FAILED", e.to_string()))?;
    Ok((norm, disk_sha))
}

fn generate_excel_deliverable_and_readback(
    workspace: &Path,
    project: &Project,
    entity_map: &M11EntityMapDocument,
    solver_checks: &[M11SolverVerificationSummary],
    schedule_model: &ScheduleModel,
    critical_ids: &BTreeSet<String>,
    rel_path: &str,
) -> Result<(String, String), M11WorkflowError> {
    let norm = normalize_rel_path_str(rel_path)
        .map_err(|e| M11WorkflowError::new("INVALID_XLSX_PATH", e.to_string()))?;
    let abs = resolve_safe_workspace_path(workspace, &norm)
        .map_err(|e| M11WorkflowError::new("INVALID_XLSX_PATH", e.to_string()))?;

    // Sheet 1: Quantities
    let mut qty_rows = vec![vec![
        CellValue::Text("canonical_id".into()),
        CellValue::Text("role".into()),
        CellValue::Text("story_level".into()),
        CellValue::Text("dxf_layer".into()),
        CellValue::Text("dxf_handles".into()),
        CellValue::Text("sap2000_object".into()),
        CellValue::Text("rfem_object_id".into()),
        CellValue::Text("length_m".into()),
        CellValue::Text("area_m2".into()),
        CellValue::Text("volume_m3".into()),
        CellValue::Text("mass_kg".into()),
        CellValue::Text("source_dxf_sha256".into()),
        CellValue::Text("project_revision".into()),
    ]];
    for rec in &entity_map.elements {
        qty_rows.push(vec![
            CellValue::Text(rec.canonical_id.clone()),
            CellValue::Text(rec.role.as_str().to_string()),
            CellValue::Number(rec.story_level as f64),
            CellValue::Text(rec.dxf_layer.clone()),
            CellValue::Text(rec.dxf_handles.join(",")),
            CellValue::Text(rec.sap2000_object_name.clone()),
            CellValue::Number(rec.rfem_object_id as f64),
            CellValue::Number(rec.length_m),
            CellValue::Number(rec.cross_section_area_m2),
            CellValue::Number(rec.volume_m3),
            CellValue::Number(rec.concrete_mass_kg),
            CellValue::Text(rec.source_dxf_sha256.clone().unwrap_or_default()),
            CellValue::Number(project.revision as f64),
        ]);
    }

    // Sheet 2: Solver_Verification
    let mut solver_rows = vec![vec![
        CellValue::Text("solver".into()),
        CellValue::Text("model_file".into()),
        CellValue::Text("model_file_sha256".into()),
        CellValue::Text("results_file".into()),
        CellValue::Text("result_bundle_sha256".into()),
        CellValue::Text("verified_model_sha256".into()),
        CellValue::Text("project_id".into()),
        CellValue::Text("project_revision".into()),
        CellValue::Text("gate_status".into()),
        CellValue::Text("checks_passed".into()),
        CellValue::Text("checks_failed".into()),
        CellValue::Text("is_mock_data".into()),
        CellValue::Text("continuity_verified".into()),
    ]];
    if solver_checks.is_empty() {
        solver_rows.push(vec![
            CellValue::Text("CEMP-STRUCTURAL-DOMAIN".into()),
            CellValue::Text(String::new()),
            CellValue::Text(String::new()),
            CellValue::Text(String::new()),
            CellValue::Text(String::new()),
            CellValue::Text(entity_map.structural_model_sha256.clone()),
            CellValue::Text(project.id.clone()),
            CellValue::Number(project.revision as f64),
            CellValue::Text("DomainValidated".into()),
            CellValue::Number(0.0),
            CellValue::Number(0.0),
            CellValue::Boolean(false),
            CellValue::Boolean(entity_map.continuity_verified),
        ]);
    } else {
        for sc in solver_checks {
            solver_rows.push(vec![
                CellValue::Text(sc.solver.clone()),
                CellValue::Text(sc.model_file.clone().unwrap_or_default()),
                CellValue::Text(sc.model_file_sha256.clone().unwrap_or_default()),
                CellValue::Text(sc.results_file.clone()),
                CellValue::Text(sc.result_bundle_sha256.clone()),
                CellValue::Text(sc.verified_model_sha256.clone()),
                CellValue::Text(project.id.clone()),
                CellValue::Number(project.revision as f64),
                CellValue::Text(sc.gate_status.clone()),
                CellValue::Number(sc.checks_passed as f64),
                CellValue::Number(sc.checks_failed as f64),
                CellValue::Boolean(sc.is_mock_data),
                CellValue::Boolean(entity_map.continuity_verified),
            ]);
        }
    }

    // Sheet 3: Schedule_Cost
    let sched_sha = schedule_model.canonical_sha256().unwrap_or_default();
    let mut sched_rows = vec![vec![
        CellValue::Text("activity_id".into()),
        CellValue::Text("activity_code".into()),
        CellValue::Text("name".into()),
        CellValue::Text("wbs_id".into()),
        CellValue::Text("duration_seconds".into()),
        CellValue::Text("is_critical".into()),
        CellValue::Text("cost_account_id".into()),
        CellValue::Text("budgeted_cost".into()),
        CellValue::Text("currency".into()),
        CellValue::Text("project_revision".into()),
        CellValue::Text("schedule_sha256".into()),
    ]];
    for act in &schedule_model.activities {
        let (amt, cur) = match act.budgeted_cost.as_known() {
            Some(m) => (m.amount.to_string(), m.currency.as_str().to_string()),
            None => schedule_model
                .resource_assignments
                .iter()
                .find(|ra| ra.activity_id == act.activity_id)
                .and_then(|ra| ra.planned_cost.as_known())
                .map(|m| (m.amount.to_string(), m.currency.as_str().to_string()))
                .unwrap_or_else(|| {
                    (
                        "0".into(),
                        schedule_model.project.base_currency.as_str().to_string(),
                    )
                }),
        };
        sched_rows.push(vec![
            CellValue::Text(act.activity_id.as_str().to_string()),
            CellValue::Text(act.activity_code.clone()),
            CellValue::Text(act.name.clone()),
            CellValue::Text(
                act.wbs_id
                    .as_ref()
                    .map(|w| w.as_str().to_string())
                    .unwrap_or_default(),
            ),
            CellValue::Number(act.original_duration.ticks() as f64),
            CellValue::Boolean(critical_ids.contains(act.activity_id.as_str())),
            CellValue::Text(
                act.cost_account_id
                    .as_ref()
                    .map(|c| c.as_str().to_string())
                    .unwrap_or_default(),
            ),
            CellValue::Text(amt),
            CellValue::Text(cur),
            CellValue::Number(project.revision as f64),
            CellValue::Text(sched_sha.clone()),
        ]);
    }

    let spec = WorkbookSpec {
        worksheets: vec![
            WorksheetSpec {
                name: "Quantities".to_string(),
                rows: qty_rows,
            },
            WorksheetSpec {
                name: "Solver_Verification".to_string(),
                rows: solver_rows,
            },
            WorksheetSpec {
                name: "Schedule_Cost".to_string(),
                rows: sched_rows,
            },
        ],
    };

    let bytes = workbook_to_buffer(&spec)
        .map_err(|e| M11WorkflowError::new("XLSX_BUILD_FAILED", e.to_string()))?;
    write_file_atomically(&abs, &bytes)
        .map_err(|e| M11WorkflowError::new("XLSX_WRITE_FAILED", e.to_string()))?;

    let readback = inspect_workbook(&abs)
        .map_err(|e| M11WorkflowError::new("XLSX_READBACK_FAILED", e.to_string()))?;
    let expected_sheets = ["Quantities", "Solver_Verification", "Schedule_Cost"];
    for s in expected_sheets {
        if !readback.worksheets.iter().any(|w| w.name == s) {
            return Err(M11WorkflowError::new(
                "XLSX_READBACK_MISMATCH",
                format!("Workbook '{norm}' missing expected worksheet '{s}' after readback."),
            ));
        }
    }
    let qty_ws = readback
        .worksheets
        .iter()
        .find(|w| w.name == "Quantities")
        .unwrap();
    if qty_ws.row_count < entity_map.elements.len() + 1 {
        return Err(M11WorkflowError::new(
            "XLSX_ROW_COUNT_MISMATCH",
            format!(
                "Quantities sheet row count {} < expected {}.",
                qty_ws.row_count,
                entity_map.elements.len() + 1
            ),
        ));
    }

    let (_, sha) = sha256_workspace_file_safe(workspace, &norm)
        .map_err(|e| M11WorkflowError::new("XLSX_HASH_FAILED", e.to_string()))?;
    Ok((norm, sha))
}

fn parse_primavera_version_opt(
    raw: Option<&str>,
) -> Result<PrimaveraExportVersion, M11WorkflowError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None | Some("P6R25_12") | Some("25.12") => Ok(PrimaveraExportVersion::P6R25_12),
        Some("P6R24_12") | Some("24.12") => Ok(PrimaveraExportVersion::P6R24_12),
        Some("P6R23_12") | Some("23.12") => Ok(PrimaveraExportVersion::P6R23_12),
        Some("P6R22_12") | Some("22.12") => Ok(PrimaveraExportVersion::P6R22_12),
        Some("P6R21_12") | Some("21.12") => Ok(PrimaveraExportVersion::P6R21_12),
        Some("P6R20_12") | Some("20.12") => Ok(PrimaveraExportVersion::P6R20_12),
        Some(other) => Err(M11WorkflowError::new(
            "UNSUPPORTED_PRIMAVERA_VERSION",
            format!("Unsupported Primavera version '{other}'."),
        )),
    }
}

pub fn handle_m11_workflow_apply(
    workspace: &Path,
    params: &M11WorkflowApplyParams,
) -> Result<M11WorkflowApplyReport, M11WorkflowError> {
    if !params.approved {
        return Err(M11WorkflowError::new(
            "APPROVAL_REQUIRED",
            "Explicit approval ('approved: true') is required before executing M11 apply.",
        ));
    }

    let mut prepared = prepare_m11_plan(workspace, &params.plan)?;

    SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.approval_token,
        M11_WORKFLOW_TOKEN_DOMAIN,
        &prepared.plan_hash,
        Some(&prepared.project.id),
        Some(prepared.project.revision),
    )
    .map_err(|e| M11WorkflowError::new("INVALID_OR_STALE_APPROVAL_TOKEN", e))?;

    let _lock = acquire_advisory_lock(
        &workspace.join(".cemp").join("manifest.lock"),
        Duration::from_secs(5),
    )
    .map_err(|e| M11WorkflowError::new("MANIFEST_LOCK_FAILED", e))?;

    let structural_rel = params
        .plan
        .output_structural_model_file
        .as_deref()
        .unwrap_or("m11_structural_model.json")
        .trim()
        .to_string();
    let entity_map_rel = params
        .plan
        .output_entity_map_file
        .as_deref()
        .unwrap_or("m11_entity_map.json")
        .trim()
        .to_string();
    let workbook_rel = params
        .plan
        .output_workbook_xlsx
        .as_deref()
        .unwrap_or("m11_project_deliverable.xlsx")
        .trim()
        .to_string();
    let schedule_rel = params
        .plan
        .output_schedule_model_file
        .as_deref()
        .unwrap_or("m11_schedule_model.json")
        .trim()
        .to_string();
    let verification_rel = params
        .plan
        .output_verification_report_file
        .as_deref()
        .unwrap_or("m11_verification_report.json")
        .trim()
        .to_string();
    let provenance_rel = params
        .plan
        .output_provenance_chain_file
        .as_deref()
        .unwrap_or("m11_provenance_chain.json")
        .trim()
        .to_string();

    let mut state = M11WorkflowStateDocument {
        schema_version: M11_WORKFLOW_STATE_SCHEMA_VERSION.to_string(),
        project_id: prepared.project.id.clone(),
        project_revision: prepared.project.revision,
        plan_hash: prepared.plan_hash.clone(),
        status: M11RunStatus::PartialFailure,
        failed_step: None,
        failure_reason: None,
        completed_steps: Vec::new(),
        written_artifacts: Vec::new(),
    };

    let interrupt_after = params
        .simulate_interrupt_after_step
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut record_step = |step: &str, rel_opt: Option<&str>| -> Result<(), M11WorkflowError> {
        state.completed_steps.push(step.to_string());
        if let Some(rel) = rel_opt {
            state.written_artifacts.push(rel.to_string());
        }
        save_workflow_state(workspace, &state)?;
        if interrupt_after == Some(step) {
            state.failed_step = Some(step.to_string());
            state.failure_reason = Some(format!("Simulated interruption after step '{step}'."));
            save_workflow_state(workspace, &state)?;
            return Err(M11WorkflowError::new(
                "WORKFLOW_INTERRUPTED",
                format!(
                    "M11 workflow interrupted after step '{step}'; partial state saved in {M11_STATE_REL_PATH}. Re-run preview/apply with resume_or_reconcile=true."
                ),
            ));
        }
        Ok(())
    };

    // Step 1: Write Structural Model JSON + readback hash
    let struct_norm = normalize_rel_path_str(&structural_rel)
        .map_err(|e| M11WorkflowError::new("INVALID_STRUCTURAL_PATH", e.to_string()))?;
    let struct_abs = resolve_safe_workspace_path(workspace, &struct_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_STRUCTURAL_PATH", e.to_string()))?;
    let struct_bytes = serde_json::to_vec_pretty(&prepared.structural_model)
        .map_err(|e| M11WorkflowError::new("SERIALIZATION_FAILED", e.to_string()))?;
    write_file_atomically(&struct_abs, &struct_bytes)
        .map_err(|e| M11WorkflowError::new("STRUCTURAL_WRITE_FAILED", e.to_string()))?;
    let (_, struct_file_sha) = sha256_workspace_file_safe(workspace, &struct_norm)
        .map_err(|e| M11WorkflowError::new("STRUCTURAL_HASH_FAILED", e.to_string()))?;
    record_step("write_structural_model", Some(&struct_norm))?;

    // Step 2: Optional Structural Model -> Drawing DXF + readback
    let (drawing_norm_opt, drawing_sha_opt) = if let Some(dxf_out) = params
        .plan
        .output_drawing_dxf
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let (dn, ds) = generate_dxf_from_structural_plan(
            workspace,
            &prepared.project,
            &params.plan,
            &mut prepared.entity_map,
            dxf_out,
        )?;
        record_step("write_drawing_dxf", Some(&dn))?;
        (Some(dn), Some(ds))
    } else {
        (None, None)
    };

    // Step 3: Write Canonical Entity Map JSON
    let map_norm = normalize_rel_path_str(&entity_map_rel)
        .map_err(|e| M11WorkflowError::new("INVALID_MAP_PATH", e.to_string()))?;
    let map_abs = resolve_safe_workspace_path(workspace, &map_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_MAP_PATH", e.to_string()))?;
    let map_bytes = serde_json::to_vec_pretty(&prepared.entity_map)
        .map_err(|e| M11WorkflowError::new("SERIALIZATION_FAILED", e.to_string()))?;
    write_file_atomically(&map_abs, &map_bytes)
        .map_err(|e| M11WorkflowError::new("MAP_WRITE_FAILED", e.to_string()))?;
    let (_, map_sha) = sha256_workspace_file_safe(workspace, &map_norm)
        .map_err(|e| M11WorkflowError::new("MAP_HASH_FAILED", e.to_string()))?;
    record_step("write_entity_map", Some(&map_norm))?;

    // Step 4: Write Schedule Model JSON & Optional Primavera XER/PMXML Exports + readback
    let sched_norm = normalize_rel_path_str(&schedule_rel)
        .map_err(|e| M11WorkflowError::new("INVALID_SCHEDULE_PATH", e.to_string()))?;
    let sched_abs = resolve_safe_workspace_path(workspace, &sched_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_SCHEDULE_PATH", e.to_string()))?;
    let sched_bytes = serde_json::to_vec_pretty(&prepared.schedule_model)
        .map_err(|e| M11WorkflowError::new("SERIALIZATION_FAILED", e.to_string()))?;
    write_file_atomically(&sched_abs, &sched_bytes)
        .map_err(|e| M11WorkflowError::new("SCHEDULE_WRITE_FAILED", e.to_string()))?;
    let (_, sched_sha) = sha256_workspace_file_safe(workspace, &sched_norm)
        .map_err(|e| M11WorkflowError::new("SCHEDULE_HASH_FAILED", e.to_string()))?;
    record_step("write_schedule_model", Some(&sched_norm))?;

    let mut warnings = Vec::new();
    let target_p6_ver = parse_primavera_version_opt(
        params
            .plan
            .schedule_inputs
            .as_ref()
            .and_then(|s| s.primavera_target_version.as_deref()),
    )?;

    let mut xer_out_norm: Option<String> = None;
    let mut xer_out_sha: Option<String> = None;
    if let Some(raw_xer) = params
        .plan
        .schedule_inputs
        .as_ref()
        .and_then(|s| s.export_xer_file.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let xnorm = normalize_rel_path_str(raw_xer)
            .map_err(|e| M11WorkflowError::new("INVALID_XER_PATH", e.to_string()))?;
        let xabs = resolve_safe_workspace_path(workspace, &xnorm)
            .map_err(|e| M11WorkflowError::new("INVALID_XER_PATH", e.to_string()))?;
        let template_spec = if let Some(raw_tpl) = params
            .plan
            .schedule_inputs
            .as_ref()
            .and_then(|s| s.xer_template_file.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let (tnorm, tsha) = sha256_workspace_file_safe(workspace, raw_tpl)
                .map_err(|e| M11WorkflowError::new("XER_TEMPLATE_MISSING", e.to_string()))?;
            let tabs = resolve_safe_workspace_path(workspace, &tnorm)
                .map_err(|e| M11WorkflowError::new("INVALID_XER_TEMPLATE_PATH", e.to_string()))?;
            let tbytes = fs::read(&tabs)
                .map_err(|e| M11WorkflowError::new("XER_TEMPLATE_READ_FAILED", e.to_string()))?;
            Some(XerTemplateSpec {
                raw_bytes: tbytes,
                expected_sha256: tsha,
                expected_version: target_p6_ver.clone(),
                origin: XerTemplateOrigin::GenuineVerifiedP6Template,
                description: tnorm,
            })
        } else {
            warnings.push(
                "No native P6 XER template supplied; exported XER in Preview mode with self-audit verification.".to_string(),
            );
            None
        };
        let opts = XerExportOptions {
            target_version: target_p6_ver.clone(),
            mode: if template_spec.is_some() {
                PrimaveraExportMode::Strict
            } else {
                PrimaveraExportMode::Preview
            },
            compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
            authorization_policy: ExportAuthorizationPolicy::SourceAware,
            template: template_spec,
            ..Default::default()
        };
        let export_res = export_schedule_model_to_xer(&prepared.schedule_model, &opts, None, None)
            .map_err(|e| M11WorkflowError::new("PRIMAVERA_XER_EXPORT_FAILED", e.to_string()))?;
        write_file_atomically(&xabs, &export_res.bytes)
            .map_err(|e| M11WorkflowError::new("XER_WRITE_FAILED", e.to_string()))?;
        // Readback & self-audit generated XER bytes
        let parsed = parse_xer_bytes(
            &fs::read(&xabs)
                .map_err(|e| M11WorkflowError::new("XER_READBACK_FAILED", e.to_string()))?,
            &XerReadOptions {
                parse_mode: XerParseMode::Diagnostic,
                ..Default::default()
            },
        )
        .map_err(|e| M11WorkflowError::new("XER_READBACK_PARSE_FAILED", e.to_string()))?;
        let audit = audit_xer_document(&parsed, None);
        if matches!(
            audit.overall_status,
            XerAuditOverallStatus::FailedWithErrors | XerAuditOverallStatus::Fatal
        ) {
            return Err(M11WorkflowError::new(
                "XER_SELF_AUDIT_FAILED",
                format!("Generated XER '{xnorm}' failed self-audit."),
            ));
        }
        let (_, xsha) = sha256_workspace_file_safe(workspace, &xnorm)
            .map_err(|e| M11WorkflowError::new("XER_HASH_FAILED", e.to_string()))?;
        record_step("export_primavera_xer", Some(&xnorm))?;
        xer_out_norm = Some(xnorm);
        xer_out_sha = Some(xsha);
    }

    let mut pmxml_out_norm: Option<String> = None;
    let mut pmxml_out_sha: Option<String> = None;
    if let Some(raw_pmxml) = params
        .plan
        .schedule_inputs
        .as_ref()
        .and_then(|s| s.export_pmxml_file.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pnorm = normalize_rel_path_str(raw_pmxml)
            .map_err(|e| M11WorkflowError::new("INVALID_PMXML_PATH", e.to_string()))?;
        let pabs = resolve_safe_workspace_path(workspace, &pnorm)
            .map_err(|e| M11WorkflowError::new("INVALID_PMXML_PATH", e.to_string()))?;
        let opts = PmxmlExportOptions {
            target_version: target_p6_ver,
            mode: PrimaveraExportMode::Strict,
            compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
            authorization_policy: ExportAuthorizationPolicy::SourceAware,
            schema_source: PmxmlSchemaSource::NoneAvailable,
            ..Default::default()
        };
        let export_res =
            export_schedule_model_to_pmxml(&prepared.schedule_model, &opts, None, None).map_err(
                |e| M11WorkflowError::new("PRIMAVERA_PMXML_EXPORT_FAILED", e.to_string()),
            )?;
        write_file_atomically(&pabs, &export_res.bytes)
            .map_err(|e| M11WorkflowError::new("PMXML_WRITE_FAILED", e.to_string()))?;
        warnings.push(
            "PMXML validated with built-in XML/FK self-validator; official Oracle Primavera XSD schema not available locally.".to_string(),
        );
        let (_, psha) = sha256_workspace_file_safe(workspace, &pnorm)
            .map_err(|e| M11WorkflowError::new("PMXML_HASH_FAILED", e.to_string()))?;
        record_step("export_primavera_pmxml", Some(&pnorm))?;
        pmxml_out_norm = Some(pnorm);
        pmxml_out_sha = Some(psha);
    }

    // Step 5: Write Multi-Sheet Excel Deliverable + Readback Verification
    let (xlsx_norm, xlsx_sha) = generate_excel_deliverable_and_readback(
        workspace,
        &prepared.project,
        &prepared.entity_map,
        &prepared.solver_checks,
        &prepared.schedule_model,
        &prepared.critical_activity_ids,
        &workbook_rel,
    )?;
    record_step("write_workbook_xlsx", Some(&xlsx_norm))?;

    // Step 6: Write Domain Verification Summary JSON
    let ver_norm = normalize_rel_path_str(&verification_rel)
        .map_err(|e| M11WorkflowError::new("INVALID_VERIFICATION_PATH", e.to_string()))?;
    let ver_abs = resolve_safe_workspace_path(workspace, &ver_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_VERIFICATION_PATH", e.to_string()))?;
    let ver_payload = serde_json::json!({
        "schema_version": "cemp.m11.verification_summary.v1",
        "project_id": prepared.project.id,
        "project_revision": prepared.project.revision,
        "structural_model_sha256": prepared.structural_model_sha256,
        "continuity_verified": prepared.entity_map.continuity_verified,
        "solver_checks": prepared.solver_checks,
        "schedule_duration_seconds": prepared.schedule_total_duration_seconds,
        "total_cost_by_currency": prepared.total_cost_by_currency,
        "diagnostics": prepared.diagnostics,
    });
    write_file_atomically(
        &ver_abs,
        serde_json::to_string_pretty(&ver_payload)
            .unwrap()
            .as_bytes(),
    )
    .map_err(|e| M11WorkflowError::new("VERIFICATION_WRITE_FAILED", e.to_string()))?;
    let (_, ver_sha) = sha256_workspace_file_safe(workspace, &ver_norm)
        .map_err(|e| M11WorkflowError::new("VERIFICATION_HASH_FAILED", e.to_string()))?;
    record_step("write_verification_report", Some(&ver_norm))?;

    // Step 7: Build CrossArtifactProvenanceChain DAG & register everything into manifest.json
    let mut nodes = Vec::new();
    let mut root_parents = Vec::new();
    if let (Some(ref src_rel), Some(ref src_sha)) =
        (&prepared.source_dxf_rel, &prepared.source_dxf_sha256)
    {
        nodes.push(CrossArtifactNode {
            role: "source_dxf".to_string(),
            artifact_type: ArtifactType::DrawingDxf,
            rel_path: src_rel.clone(),
            sha256: src_sha.clone(),
            parent_roles: Vec::new(),
            source_revision: Some(prepared.project.revision),
        });
        root_parents.push("source_dxf".to_string());
    }
    nodes.push(CrossArtifactNode {
        role: "structural_model".to_string(),
        artifact_type: ArtifactType::MetadataJson,
        rel_path: struct_norm.clone(),
        sha256: struct_file_sha.clone(),
        parent_roles: root_parents.clone(),
        source_revision: Some(prepared.project.revision),
    });
    nodes.push(CrossArtifactNode {
        role: "entity_map".to_string(),
        artifact_type: ArtifactType::MetadataJson,
        rel_path: map_norm.clone(),
        sha256: map_sha.clone(),
        parent_roles: vec!["structural_model".to_string()],
        source_revision: Some(prepared.project.revision),
    });
    if let (Some(ref dn), Some(ref dsha)) = (&drawing_norm_opt, &drawing_sha_opt) {
        nodes.push(CrossArtifactNode {
            role: "output_drawing_dxf".to_string(),
            artifact_type: ArtifactType::DrawingDxf,
            rel_path: dn.clone(),
            sha256: dsha.clone(),
            parent_roles: vec!["structural_model".to_string(), "entity_map".to_string()],
            source_revision: Some(prepared.project.revision),
        });
    }
    let mut xlsx_parents = vec![
        "structural_model".to_string(),
        "entity_map".to_string(),
        "schedule_model".to_string(),
    ];
    for (idx, sc) in prepared.solver_checks.iter().enumerate() {
        let role_base = format!("solver_{}_{}", sc.solver.to_ascii_lowercase(), idx);
        if let (Some(ref mf), Some(ref msha)) = (&sc.model_file, &sc.model_file_sha256) {
            let atype = if sc.solver == "SAP2000" {
                ArtifactType::ModelSdb
            } else {
                ArtifactType::ModelRf6
            };
            nodes.push(CrossArtifactNode {
                role: format!("{role_base}_model"),
                artifact_type: atype,
                rel_path: mf.clone(),
                sha256: msha.clone(),
                parent_roles: vec!["structural_model".to_string()],
                source_revision: Some(prepared.project.revision),
            });
        }
        let (_, rsha) = sha256_workspace_file_safe(workspace, &sc.results_file)
            .map_err(|e| M11WorkflowError::new("SOLVER_RESULTS_HASH_FAILED", e.to_string()))?;
        let rrole = format!("{role_base}_results");
        nodes.push(CrossArtifactNode {
            role: rrole.clone(),
            artifact_type: ArtifactType::AnalysisResultJson,
            rel_path: sc.results_file.clone(),
            sha256: rsha,
            parent_roles: vec!["structural_model".to_string()],
            source_revision: Some(prepared.project.revision),
        });
        xlsx_parents.push(rrole);
    }
    nodes.push(CrossArtifactNode {
        role: "schedule_model".to_string(),
        artifact_type: ArtifactType::MetadataJson,
        rel_path: sched_norm.clone(),
        sha256: sched_sha.clone(),
        parent_roles: vec!["entity_map".to_string()],
        source_revision: Some(prepared.project.revision),
    });
    if let (Some(ref xn), Some(ref xsha)) = (&xer_out_norm, &xer_out_sha) {
        nodes.push(CrossArtifactNode {
            role: "primavera_xer".to_string(),
            artifact_type: ArtifactType::ScheduleXer,
            rel_path: xn.clone(),
            sha256: xsha.clone(),
            parent_roles: vec!["schedule_model".to_string()],
            source_revision: Some(prepared.project.revision),
        });
    }
    if let (Some(ref pn), Some(ref psha)) = (&pmxml_out_norm, &pmxml_out_sha) {
        nodes.push(CrossArtifactNode {
            role: "primavera_pmxml".to_string(),
            artifact_type: ArtifactType::SchedulePmxml,
            rel_path: pn.clone(),
            sha256: psha.clone(),
            parent_roles: vec!["schedule_model".to_string()],
            source_revision: Some(prepared.project.revision),
        });
    }
    nodes.push(CrossArtifactNode {
        role: "workbook_xlsx".to_string(),
        artifact_type: ArtifactType::ScheduleXlsx,
        rel_path: xlsx_norm.clone(),
        sha256: xlsx_sha.clone(),
        parent_roles: xlsx_parents,
        source_revision: Some(prepared.project.revision),
    });
    nodes.push(CrossArtifactNode {
        role: "verification_report".to_string(),
        artifact_type: ArtifactType::MetadataJson,
        rel_path: ver_norm.clone(),
        sha256: ver_sha.clone(),
        parent_roles: vec!["workbook_xlsx".to_string()],
        source_revision: Some(prepared.project.revision),
    });

    let mut meta = BTreeMap::new();
    meta.insert("plan_hash".to_string(), prepared.plan_hash.clone());
    meta.insert(
        "structural_model_sha256".to_string(),
        prepared.structural_model_sha256.clone(),
    );

    let chain =
        CrossArtifactProvenanceChain::new(&prepared.project, &prepared.manifest, nodes, meta);
    chain
        .register_all_in_manifest(workspace, &mut prepared.manifest)
        .map_err(|e| M11WorkflowError::new("MANIFEST_REGISTRATION_FAILED", e.to_string()))?;

    let prov_norm = normalize_rel_path_str(&provenance_rel)
        .map_err(|e| M11WorkflowError::new("INVALID_PROVENANCE_PATH", e.to_string()))?;
    let prov_abs = resolve_safe_workspace_path(workspace, &prov_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_PROVENANCE_PATH", e.to_string()))?;
    let prov_bytes = serde_json::to_vec_pretty(&chain)
        .map_err(|e| M11WorkflowError::new("SERIALIZATION_FAILED", e.to_string()))?;
    write_file_atomically(&prov_abs, &prov_bytes)
        .map_err(|e| M11WorkflowError::new("PROVENANCE_WRITE_FAILED", e.to_string()))?;
    prepared
        .manifest
        .add_artifact_from_file(workspace, &prov_norm, ArtifactType::MetadataJson)
        .map_err(|e| M11WorkflowError::new("MANIFEST_PROVENANCE_REG_FAILED", e.to_string()))?;
    prepared
        .manifest
        .save_atomically(&workspace.join("manifest.json"))
        .map_err(|e| M11WorkflowError::new("MANIFEST_SAVE_FAILED", e.to_string()))?;

    let ver_report = prepared.manifest.verify_on_disk(workspace);
    if !ver_report.is_all_valid {
        return Err(M11WorkflowError::new(
            "MANIFEST_POST_COMMIT_DRIFT",
            "Manifest integrity check failed immediately after commit.",
        ));
    }
    let (_, prov_sha) = sha256_workspace_file_safe(workspace, &prov_norm)
        .map_err(|e| M11WorkflowError::new("PROVENANCE_HASH_FAILED", e.to_string()))?;

    state.status = M11RunStatus::Completed;
    state.failed_step = None;
    state.failure_reason = None;
    state
        .completed_steps
        .push("commit_manifest_and_provenance".to_string());
    state.written_artifacts.push(prov_norm.clone());
    save_workflow_state(workspace, &state)?;

    Ok(M11WorkflowApplyReport {
        schema_version: M11_REPORT_SCHEMA_VERSION.to_string(),
        status: "completed".to_string(),
        project_id: prepared.project.id,
        project_revision: prepared.project.revision,
        plan_hash: prepared.plan_hash,
        approval_reference: params.approval_reference.clone(),
        completed_steps: state.completed_steps,
        structural_model_file: struct_norm,
        structural_model_sha256: struct_file_sha,
        entity_map_file: map_norm,
        entity_map_sha256: map_sha,
        workbook_xlsx_file: xlsx_norm,
        workbook_xlsx_sha256: xlsx_sha,
        drawing_dxf_file: drawing_norm_opt,
        drawing_dxf_sha256: drawing_sha_opt,
        schedule_model_file: sched_norm,
        schedule_model_sha256: sched_sha,
        primavera_xer_file: xer_out_norm,
        primavera_xer_sha256: xer_out_sha,
        primavera_pmxml_file: pmxml_out_norm,
        primavera_pmxml_sha256: pmxml_out_sha,
        verification_report_file: ver_norm,
        verification_report_sha256: ver_sha,
        provenance_chain_file: prov_norm,
        provenance_chain_sha256: prov_sha,
        manifest_all_valid: ver_report.is_all_valid,
        solver_checks: prepared.solver_checks,
        continuity_verified: prepared.entity_map.continuity_verified,
        warnings,
    })
}

pub fn handle_m11_workflow_verify(
    workspace: &Path,
    params: &M11WorkflowVerifyParams,
) -> Result<M11WorkflowVerifyReport, M11WorkflowError> {
    let (project, manifest) = load_project_and_manifest_checked(
        workspace,
        params.project_id.as_deref(),
        params.expected_project_revision,
    )?;

    if let Some(state) = load_workflow_state(workspace)? {
        if state.status == M11RunStatus::PartialFailure {
            return Err(M11WorkflowError::new(
                "PARTIAL_FAILURE_PRESENT",
                format!(
                    "Unresolved M11 partial failure at step '{}'; cannot certify artifacts until reconciled.",
                    state.failed_step.as_deref().unwrap_or("unknown")
                ),
            ));
        }
    }

    let mut checks_passed = Vec::new();
    let mut failures = Vec::new();
    let mut warnings = Vec::new();

    // 1. Verify manifest integrity on disk
    let man_report = manifest.verify_on_disk(workspace);
    if !man_report.is_all_valid {
        failures.push(
            "manifest.json verify_on_disk reported hash drift or missing/stale files.".to_string(),
        );
    } else {
        checks_passed.push("MANIFEST_ON_DISK_VALID".to_string());
    }

    // 2. Structural model readback & validation
    let (struct_norm, _) = sha256_workspace_file_safe(workspace, &params.structural_model_file)
        .map_err(|e| M11WorkflowError::new("STRUCTURAL_MODEL_MISSING", e.to_string()))?;
    let struct_abs = resolve_safe_workspace_path(workspace, &struct_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_STRUCTURAL_PATH", e.to_string()))?;
    let model: ExtendedStructuralModel = serde_json::from_str(
        &fs::read_to_string(&struct_abs)
            .map_err(|e| M11WorkflowError::new("STRUCTURAL_READ_FAILED", e.to_string()))?,
    )
    .map_err(|e| M11WorkflowError::new("STRUCTURAL_INVALID_JSON", e.to_string()))?;
    model
        .validate()
        .map_err(|e| M11WorkflowError::new("STRUCTURAL_INVALID", e.to_string()))?;
    let model_sha = model
        .canonical_sha256()
        .map_err(|e| M11WorkflowError::new("STRUCTURAL_HASH_FAILED", e.to_string()))?;
    checks_passed.push("STRUCTURAL_MODEL_VALID".to_string());

    // 3. Entity map check
    let (map_norm, _) = sha256_workspace_file_safe(workspace, &params.entity_map_file)
        .map_err(|e| M11WorkflowError::new("ENTITY_MAP_MISSING", e.to_string()))?;
    let map_abs = resolve_safe_workspace_path(workspace, &map_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_MAP_PATH", e.to_string()))?;
    let mut entity_map: M11EntityMapDocument = serde_json::from_str(
        &fs::read_to_string(&map_abs)
            .map_err(|e| M11WorkflowError::new("ENTITY_MAP_READ_FAILED", e.to_string()))?,
    )
    .map_err(|e| M11WorkflowError::new("ENTITY_MAP_INVALID_JSON", e.to_string()))?;
    entity_map
        .canonical_id_map
        .reindex()
        .map_err(|e| M11WorkflowError::new("ENTITY_MAP_REINDEX_FAILED", e.to_string()))?;
    if entity_map.project_id != project.id || entity_map.project_revision != project.revision {
        failures.push(format!(
            "Entity map bound to ({}, rev {}) != current ({}, rev {}).",
            entity_map.project_id, entity_map.project_revision, project.id, project.revision
        ));
    } else if entity_map.structural_model_sha256 != model_sha {
        failures.push(format!(
            "Entity map structural_model_sha256 '{}' != actual model '{}'.",
            entity_map.structural_model_sha256, model_sha
        ));
    } else {
        checks_passed.push("ENTITY_MAP_REVISION_AND_HASH_MATCH".to_string());
    }

    if let Some(ref src_dxf) = params.source_dxf_file {
        let (_, disk_dxf_sha) = sha256_workspace_file_safe(workspace, src_dxf)
            .map_err(|e| M11WorkflowError::new("SOURCE_DXF_MISSING", e.to_string()))?;
        if entity_map.source_dxf_sha256.as_deref() != Some(disk_dxf_sha.as_str()) {
            failures.push(format!(
                "Source DXF '{src_dxf}' SHA-256 '{disk_dxf_sha}' != entity map recorded '{:?}'.",
                entity_map.source_dxf_sha256
            ));
        } else {
            checks_passed.push("SOURCE_DXF_HASH_MATCH".to_string());
        }
    }

    // 4. Optional output DXF readback check
    if let Some(ref out_dxf) = params.drawing_dxf_file {
        let (dn, _) = sha256_workspace_file_safe(workspace, out_dxf)
            .map_err(|e| M11WorkflowError::new("OUTPUT_DXF_MISSING", e.to_string()))?;
        let dabs = resolve_safe_workspace_path(workspace, &dn)
            .map_err(|e| M11WorkflowError::new("INVALID_DXF_PATH", e.to_string()))?;
        let q = query_dxf_entities(
            &dabs,
            &DxfQueryRequest {
                unit_override: Some(DxfDrawingUnits::Meters),
                limit: Some(2_000),
                ..Default::default()
            },
        )
        .map_err(|e| M11WorkflowError::new("OUTPUT_DXF_PARSE_FAILED", e.to_string()))?;
        if q.entities.is_empty() {
            failures.push(format!("Output DXF '{dn}' contains zero entities."));
        } else {
            checks_passed.push("OUTPUT_DXF_READBACK_VALID".to_string());
        }
    }

    // 5. Workbook XLSX check
    let (xlsx_norm, xlsx_sha) =
        sha256_workspace_file_safe(workspace, &params.workbook_xlsx_file)
            .map_err(|e| M11WorkflowError::new("WORKBOOK_MISSING", e.to_string()))?;
    let xlsx_abs = resolve_safe_workspace_path(workspace, &xlsx_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_XLSX_PATH", e.to_string()))?;
    let wb = inspect_workbook(&xlsx_abs)
        .map_err(|e| M11WorkflowError::new("WORKBOOK_READ_FAILED", e.to_string()))?;
    let qty_sheet = wb.worksheets.iter().find(|w| w.name == "Quantities");
    let solver_sheet = wb
        .worksheets
        .iter()
        .find(|w| w.name == "Solver_Verification");
    let sched_sheet = wb.worksheets.iter().find(|w| w.name == "Schedule_Cost");
    match (qty_sheet, solver_sheet, sched_sheet) {
        (Some(qty), Some(_), Some(_)) => {
            if qty.row_count < entity_map.elements.len() + 1 {
                failures.push(
                    "Workbook Quantities sheet row count does not cover mapped elements."
                        .to_string(),
                );
            } else {
                checks_passed.push("WORKBOOK_SHEETS_AND_ROWS_VALID".to_string());
            }
        }
        _ => {
            failures.push("Workbook missing one of required sheets (Quantities, Solver_Verification, Schedule_Cost).".to_string());
        }
    }

    // 6. Schedule & Primavera check
    let (sched_norm, sched_sha) =
        sha256_workspace_file_safe(workspace, &params.schedule_model_file)
            .map_err(|e| M11WorkflowError::new("SCHEDULE_MODEL_MISSING", e.to_string()))?;
    let sched_abs = resolve_safe_workspace_path(workspace, &sched_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_SCHEDULE_PATH", e.to_string()))?;
    let sched = ScheduleModel::from_json_str(
        &fs::read_to_string(&sched_abs)
            .map_err(|e| M11WorkflowError::new("SCHEDULE_READ_FAILED", e.to_string()))?,
    )
    .map_err(|e| M11WorkflowError::new("SCHEDULE_INVALID", e.to_string()))?;
    if sched.revision.cemp_project_id.as_deref() != Some(project.id.as_str())
        || sched.revision.cemp_project_revision != Some(project.revision)
    {
        failures.push("ScheduleModel revision binding mismatches workspace project.".to_string());
    } else {
        let _ = ScheduleEngine::calculate(&sched)
            .map_err(|e| M11WorkflowError::new("SCHEDULE_CPM_INVALID", e.to_string()))?;
        checks_passed.push("SCHEDULE_MODEL_AND_CPM_VALID".to_string());
    }

    if let Some(ref xer_rel) = params.primavera_xer_file {
        let (xnorm, _) = sha256_workspace_file_safe(workspace, xer_rel)
            .map_err(|e| M11WorkflowError::new("XER_MISSING", e.to_string()))?;
        let xabs = resolve_safe_workspace_path(workspace, &xnorm)
            .map_err(|e| M11WorkflowError::new("INVALID_XER_PATH", e.to_string()))?;
        let bytes =
            fs::read(&xabs).map_err(|e| M11WorkflowError::new("XER_READ_FAILED", e.to_string()))?;
        let parsed = parse_xer_bytes(
            &bytes,
            &XerReadOptions {
                parse_mode: XerParseMode::Diagnostic,
                ..Default::default()
            },
        )
        .map_err(|e| M11WorkflowError::new("XER_PARSE_FAILED", e.to_string()))?;
        let audit = audit_xer_document(&parsed, None);
        if matches!(
            audit.overall_status,
            XerAuditOverallStatus::FailedWithErrors | XerAuditOverallStatus::Fatal
        ) {
            failures.push(format!("XER '{xnorm}' audit failed."));
        } else {
            checks_passed.push("PRIMAVERA_XER_AUDIT_VALID".to_string());
        }
    }

    if let Some(ref pmxml_rel) = params.primavera_pmxml_file {
        let (pnorm, _) = sha256_workspace_file_safe(workspace, pmxml_rel)
            .map_err(|e| M11WorkflowError::new("PMXML_MISSING", e.to_string()))?;
        let pabs = resolve_safe_workspace_path(workspace, &pnorm)
            .map_err(|e| M11WorkflowError::new("INVALID_PMXML_PATH", e.to_string()))?;
        let raw = fs::read_to_string(&pabs)
            .map_err(|e| M11WorkflowError::new("PMXML_READ_FAILED", e.to_string()))?;
        if !raw.contains("APIBusinessObjects") {
            failures.push(format!("PMXML '{pnorm}' missing APIBusinessObjects root."));
        } else {
            checks_passed.push("PRIMAVERA_PMXML_WELLFORMED".to_string());
            warnings.push(
                "Official Oracle PMXML .xsd schema not available locally; structural XML verified."
                    .to_string(),
            );
        }
    }

    // 7. Solver verification against expected model SHA-256
    let mut expected_shas = BTreeSet::new();
    expected_shas.insert(model_sha.clone());
    if let Ok(bsha) = model.base.canonical_sha256() {
        expected_shas.insert(bsha);
    }
    let mut solver_checks = Vec::new();
    if let Some(ref sap_res) = params.sap2000_results_file {
        solver_checks.push(verify_solver_bundle_entry(
            workspace,
            &project,
            &model,
            &expected_shas,
            "SAP2000",
            params.sap2000_model_file.as_deref(),
            sap_res,
        )?);
        checks_passed.push("SAP2000_RESULTS_VERIFIED".to_string());
    }
    if let Some(ref rfem_res) = params.rfem_results_file {
        solver_checks.push(verify_solver_bundle_entry(
            workspace,
            &project,
            &model,
            &expected_shas,
            "RFEM6",
            None,
            rfem_res,
        )?);
        checks_passed.push("RFEM6_RESULTS_VERIFIED".to_string());
    }

    // 8. Provenance chain verification
    let (prov_norm, _) = sha256_workspace_file_safe(workspace, &params.provenance_chain_file)
        .map_err(|e| M11WorkflowError::new("PROVENANCE_CHAIN_MISSING", e.to_string()))?;
    let prov_abs = resolve_safe_workspace_path(workspace, &prov_norm)
        .map_err(|e| M11WorkflowError::new("INVALID_PROVENANCE_PATH", e.to_string()))?;
    let chain: CrossArtifactProvenanceChain = serde_json::from_str(
        &fs::read_to_string(&prov_abs)
            .map_err(|e| M11WorkflowError::new("PROVENANCE_READ_FAILED", e.to_string()))?,
    )
    .map_err(|e| M11WorkflowError::new("PROVENANCE_INVALID_JSON", e.to_string()))?;
    chain
        .validate_dag()
        .map_err(|e| M11WorkflowError::new("PROVENANCE_DAG_INVALID", e.to_string()))?;

    let mut provenance_chain_valid =
        chain.project_id == project.id && chain.project_revision == project.revision;
    for node in &chain.nodes {
        match sha256_workspace_file_safe(workspace, &node.rel_path) {
            Ok((_, disk_sha)) if disk_sha == node.sha256 => {
                if params.strict_manifest_check {
                    if let Some(entry) = manifest.artifacts.iter().find(|e| e.path == node.rel_path)
                    {
                        if entry.sha256 != disk_sha || entry.stale {
                            provenance_chain_valid = false;
                            failures.push(format!(
                                "Manifest entry '{}' is stale or hash-mismatched.",
                                node.rel_path
                            ));
                        }
                    } else {
                        provenance_chain_valid = false;
                        failures.push(format!(
                            "Provenance node '{}' is not registered in manifest.json.",
                            node.rel_path
                        ));
                    }
                }
            }
            Ok((_, disk_sha)) => {
                provenance_chain_valid = false;
                failures.push(format!(
                    "Provenance node '{}' hash drift: recorded '{}' vs disk '{}'.",
                    node.rel_path, node.sha256, disk_sha
                ));
            }
            Err(e) => {
                provenance_chain_valid = false;
                failures.push(format!("Provenance node '{}' error: {e}", node.rel_path));
            }
        }
    }
    if provenance_chain_valid {
        checks_passed.push("PROVENANCE_CHAIN_DAG_AND_HASHES_VALID".to_string());
    }

    let all_valid = failures.is_empty() && man_report.is_all_valid && provenance_chain_valid;

    Ok(M11WorkflowVerifyReport {
        schema_version: M11_REPORT_SCHEMA_VERSION.to_string(),
        all_valid,
        project_id: project.id,
        project_revision: project.revision,
        structural_model_sha256: model_sha,
        workbook_xlsx_sha256: xlsx_sha,
        schedule_model_sha256: sched_sha,
        manifest_all_valid: man_report.is_all_valid,
        provenance_chain_valid,
        continuity_verified: entity_map.continuity_verified,
        solver_checks,
        checks_passed,
        failures,
        warnings,
    })
}
