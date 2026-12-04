//! # CEMP Structural Domain
//!
//! Strongly typed, vendor-neutral structural analysis domain representations and
//! verification for CEMP. Shared across structural software adapters including
//! Dlubal RFEM 6, CSI SAP2000, and CSI ETABS.
//!
//! All physical dimensions are bound to `cemp-units` quantities to prevent raw
//! dimensionless numbers across solver and MCP boundaries.

use cemp_units::{
    AngleRad, AreaM2, DensityKgM3, FiniteFactor, ForceN, ForcePerLengthNM, LengthMeter, MomentNm,
    PoissonRatio, SecondMomentOfAreaM4, SpecificWeightNM3, StressPa, ThermalExpansionPerK,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use thiserror::Error;

pub mod dynamic;
pub mod dynamic_results;
pub mod engineering_readiness;
pub mod extended_loads;
pub mod results;
pub mod sap2000_extensions;
pub mod sap2000_hardening;
pub mod sap2000_summary;
pub mod solver;
pub mod surfaces_and_connections;
pub mod typed_serde;
pub mod verification;
pub use dynamic::{
    validate_dynamic_definitions, AccelerationSample, AccelerationTimeHistory, AccelerationUnitTag,
    AccelerogramSourceKind, DampingModel, ExcitationAxis, LoadToMassConversion, MassMatrixType,
    ModalEigenSolverMethod, StructuralDampingDefinition, StructuralModalAnalysisSettings,
    StructuralNodalMass, StructuralTimeHistoryAnalysisSettings, StructuralTimeHistoryCase,
    TimeHistoryExcitation, TimeIntegrationScheme,
};
pub use dynamic_results::{
    DynamicAnalysisKind, DynamicEngineeringTables, DynamicResultValidationError,
    StructuralDynamicResultBundle, StructuralDynamicResultSet, StructuralDynamicResultSummary,
    StructuralModalModeResult, StructuralModalModeShapeNode, StructuralModalResultSet,
    StructuralTimeHistoryResultSet, TimeHistoryPeakResponse, TimeHistoryStepPoint,
    TimeHistoryStepSeries, STRUCTURAL_DYNAMIC_RESULTS_SCHEMA_VERSION,
    STRUCTURAL_DYNAMIC_RESULT_BUNDLE_SCHEMA_VERSION,
};
pub use engineering_readiness::{
    audit_earthquake_inputs, audit_material_calibration, audit_physical_topology,
    evaluate_engineering_readiness_gates, sap2000_area_rotation_from_explicit_x,
    validate_earthquake_record, AffectedDofKind, AnalysisSuitabilityStatus,
    AnalysisTypeSuitability, ComponentSignificance, ConnectedComponentSummary,
    DaskEngineeringReadinessSummary, EarthquakeInputAuditReport, EarthquakeRecordClass,
    EarthquakeRecordMetadata, EarthquakeRecordValidationEntry, EngineeringGateVerdict,
    GateStatusKind, MaterialAnomalyFinding, MaterialCalibrationReport, MaterialEvidenceClass,
    MaterialPropertyProvenanceEntry, NearNodeBandSummary, ProposedCorrectionOption,
    ReadbackConsistencySummary, SolverNumericalObservations, StageValidityStatus,
    TimeHistoryCaseAuditEntry, TopologyAuditConfig, TopologyAuditReport, TopologyConnectionFinding,
    TopologyFindingCategory, VerificationSeparationSummary, DASK_READINESS_SCHEMA_VERSION,
};
pub use extended_loads::{
    DirectionalCombinationRule, ResponseSpectrumPoint, SpectralCombinationRule,
    StabilityAnalysisType, StructuralLineLoad, StructuralResponseSpectrum,
    StructuralSpectralAnalysisSettings, StructuralStabilityAnalysisSettings, StructuralSurfaceLoad,
    StructuralTemperatureLoad, TemperatureLoadTarget,
};
pub use results::{
    RawResultUnitMetadata, StructuralEngineeringTables, StructuralLoadingMetadata,
    StructuralMemberInternalForce, StructuralNodalDisplacement, StructuralResultBundle,
    StructuralResultSet, StructuralResultSource, StructuralResultSummary,
    StructuralResultValidationError, StructuralSupportReaction, StructuralSurfaceInternalForce,
    STRUCTURAL_RESULTS_SCHEMA_VERSION, STRUCTURAL_RESULT_BUNDLE_SCHEMA_VERSION,
};
pub use sap2000_extensions::{
    build_sap2000_model_build_spec, convert_csi_u_to_engineering_nu,
    convert_engineering_nu_to_csi_u, is_sap2000_builtin_default_material,
    map_sap2000_results_to_bundles, map_sap2000_results_to_bundles_with_options,
    map_sap2000_snapshot_to_extended_model, normalize_sap2000_model_path,
    validate_csi_orthotropic_elasticity, Sap2000BuildAreaUniformLoad,
    Sap2000BuildFrameDistributedLoad, Sap2000BuildFramePointLoad, Sap2000BuildGroupAssign,
    Sap2000BuildModalCase, Sap2000BuildNodalForce, Sap2000BuildRsCase, Sap2000BuildRsFunc,
    Sap2000BuildThCase, Sap2000BuildThFunc, Sap2000DatabaseTablesCrossCheck, Sap2000DiaphragmGroup,
    Sap2000ExtensionError, Sap2000LoadComboRef, Sap2000LoadPatternRef, Sap2000MappedModel,
    Sap2000MappedResults, Sap2000ModelBuildSpec, Sap2000ModelMetadata, Sap2000NameMap,
    Sap2000RawArea, Sap2000RawAreaForceShellRow, Sap2000RawAreaSection, Sap2000RawBaseReactRow,
    Sap2000RawFrame, Sap2000RawFrameForceRow, Sap2000RawFrameSection, Sap2000RawJoint,
    Sap2000RawJointAccAbsRow, Sap2000RawJointDisplRow, Sap2000RawJointReactRow, Sap2000RawLink,
    Sap2000RawLinkForceRow, Sap2000RawLinkProperty, Sap2000RawLoadCase, Sap2000RawLoadCombo,
    Sap2000RawLoadComboItem, Sap2000RawLoadPattern, Sap2000RawMassSource, Sap2000RawMassSourceLoad,
    Sap2000RawMaterial, Sap2000RawModalPeriodRow, Sap2000RawModeShapeRow, Sap2000RawModelSnapshot,
    Sap2000RawResultsSnapshot, Sap2000RawRsCaseDetail, Sap2000RawThCaseDetail,
    Sap2000RawUnsupportedNotice, Sap2000SiBaseReaction, Sap2000SiFactors, Sap2000UnitPreset,
    Sap2000UnusedDefaultNotice, SAP2000_EXTENSIONS_SCHEMA_VERSION, SAP2000_NAME_MAP_SCHEMA_VERSION,
};
pub use sap2000_hardening::*;
pub use sap2000_summary::{
    build_sap2000_compact_analysis_summary, parse_sap2000_solver_log,
    parse_sap2000_solver_log_file, Sap2000CompactAnalysisSummary, Sap2000CriticalElementEnvelopes,
    Sap2000CriticalForcePeak, Sap2000LogSummary, Sap2000MassSummary, Sap2000ModalSummaryRow,
    Sap2000RawOutputFileRef, Sap2000ResultsDetailLevel, Sap2000SolverEquilibriumSummary,
    Sap2000StaticEquilibriumEntry, Sap2000StoryTowerEnvelopeRow, Sap2000SummaryCaseStatus,
    Sap2000SummaryInputContext, Sap2000TimeHistoryCaseEnvelope, Sap2000TowerEnvelopeSpec,
    SAP2000_ANALYSIS_SUMMARY_SCHEMA_VERSION,
};
pub use solver::{
    DiagnosticSeverity, SolverDiagnostic, SolverDiagnosticCode, SolverLifecycleEvent,
    SolverLifecycleState, SolverLifecycleStateMachine, SolverTransitionError,
};
pub use surfaces_and_connections::{
    ConnectionModelKind, ExtendedStructuralModel, ExtendedStructuralModelSummary,
    LineSupportCoordinateSystem, MaterialReference, OrthotropicAxisConvention,
    OrthotropicPropertyProvenance, RotationalDofBehavior, StructuralDiaphragmGroup,
    StructuralLineSupport, StructuralLinearLinkProperty, StructuralLinkElement,
    StructuralOrthotropicMaterial, StructuralSemiRigidJoint, StructuralSurface,
    StructuralSurfaceClassification, StructuralSurfaceLocalAxes, StructuralSurfaceOpening,
    StructuralSurfaceThickness, SurfaceNormalSense, SurfaceStiffnessType, TranslationalDofBehavior,
};
pub use verification::{
    find_column_story_continuity_gaps, verify_dynamic_structural_engineering,
    verify_extended_structural_engineering, verify_structural_engineering, AnalysisLoadingFactor,
    AnalysisProvenanceEvidence, CheckSeverity, CheckStatus, ConnectionClassification,
    ConnectionEnd, ConnectionStiffnessSpec, DeclaredResultUnits, EngineeringCheckResult,
    EvidenceReference, GateStatus, HumanEngineeringReview, InputProvenanceStatus,
    InputProvenanceSummary, LoadingVerificationSpec, MaterialConstitutiveModel, PromotionOutcome,
    PropertyProvenanceRecord, SolverExecutionEvidence, StructuralVerificationReport,
    SupportReactionConvention, UnitVerificationSpec, UnsupportedEntityKind,
    UnsupportedEntityNotice, VerificationCategory, VerificationEntityRef,
    VerificationEvidenceContext, VerificationFreshnessReport, VerificationTolerances,
    STRUCTURAL_VERIFICATION_SCHEMA_VERSION,
};

/// Validation error during model consistency and reference integrity checks.
#[derive(Error, Debug, PartialEq, Eq, Clone, Serialize, Deserialize, JsonSchema)]
pub enum StructuralValidationError {
    #[error("Duplicate ID {id} found in {entity}")]
    DuplicateId { entity: &'static str, id: u32 },

    #[error("Reference error in {entity} {id}: target {target} {target_id} does not exist")]
    MissingReference {
        entity: &'static str,
        id: u32,
        target: &'static str,
        target_id: u32,
    },

    #[error("Non-finite value found in {entity} {id} field '{field}'")]
    NonFiniteValue {
        entity: &'static str,
        id: u32,
        field: &'static str,
    },

    #[error("Invalid geometry in {entity} {id}: {reason}")]
    InvalidGeometry {
        entity: &'static str,
        id: u32,
        reason: String,
    },

    #[error("Empty line definition: line {id} has fewer than 2 nodes")]
    LineFewerThanTwoNodes { id: u32 },

    #[error("Empty collection in {entity} {id}: field '{field}' must not be empty")]
    EmptyCollection {
        entity: &'static str,
        id: u32,
        field: &'static str,
    },

    #[error("Unsupported engineering definition in {entity} {id}: {reason}")]
    UnsupportedData {
        entity: &'static str,
        id: u32,
        reason: String,
    },
}

/// Global model metadata and coordinate system definitions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralModelMetadata {
    /// Model name or file title.
    pub model_name: String,
    /// Optional unique identifier or model GUID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// Unit system (e.g., "MetricSI").
    pub unit_system: String,
    /// Coordinate system identifier (e.g., "cartesian_z_up", "cartesian_z_down").
    pub coordinate_system: String,
    /// Global gravity acceleration vector unit direction (e.g. [0.0, 0.0, -1.0]).
    pub gravity_direction: [f64; 3],
    /// Originating software adapter name and version (e.g., "RFEM 6.16.0006").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub software_source: Option<String>,
    /// User or project comments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

impl Default for StructuralModelMetadata {
    fn default() -> Self {
        Self {
            model_name: "Untitled Model".to_string(),
            model_id: None,
            unit_system: "MetricSI".to_string(),
            coordinate_system: "cartesian_z_up".to_string(),
            gravity_direction: [0.0, 0.0, -1.0],
            software_source: None,
            comment: None,
        }
    }
}

/// A 3D structural node with canonical SI coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralNode {
    pub id: u32,
    pub x: LengthMeter,
    pub y: LengthMeter,
    pub z: LengthMeter,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Supported structural line types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LineType {
    Polyline,
    Line,
    Arc,
    Circle,
    Spline,
    Other,
}

/// A line defined by an ordered list of node IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralLine {
    pub id: u32,
    pub line_type: LineType,
    pub node_ids: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Supported 1D member behavior types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MemberType {
    Beam,
    Column,
    Truss,
    TensionOnly,
    CompressionOnly,
    Rib,
    Buckling,
    Other,
}

/// A 1D structural member mapped to an underlying line geometry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralMember {
    pub id: u32,
    pub line_id: u32,
    pub member_type: MemberType,
    pub section_id: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_hinge_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_hinge_id: Option<u32>,
    /// Member rotation angle around longitudinal axis in radians.
    #[serde(
        default = "crate::typed_serde::zero_angle",
        deserialize_with = "crate::typed_serde::de_quantity_or_f64"
    )]
    pub rotation_angle_rad: AngleRad,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Material category for classification and design checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MaterialCategory {
    Steel,
    Concrete,
    Timber,
    Masonry,
    Aluminum,
    Other,
}

/// Physical material properties with dimension-safe quantities.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralMaterial {
    pub id: u32,
    pub name: String,
    pub category: MaterialCategory,
    /// Young's modulus of elasticity E.
    pub elastic_modulus: StressPa,
    /// Shear modulus G.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shear_modulus: Option<StressPa>,
    /// Validated Poisson's ratio ν in (-1.0, 0.5).
    pub poisson_ratio: PoissonRatio,
    /// Specific weight γ in N/m³.
    pub unit_weight: SpecificWeightNM3,
    /// Mass density ρ in kg/m³.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<DensityKgM3>,
    /// Thermal expansion coefficient α (1/K).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::typed_serde::de_opt_quantity_or_f64"
    )]
    pub thermal_expansion_coefficient: Option<ThermalExpansionPerK>,
    /// Yield strength fy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yield_strength: Option<StressPa>,
    /// Ultimate tensile strength fu.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultimate_strength: Option<StressPa>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// 1D cross-section geometric properties with dimension-safe quantities.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralCrossSection {
    pub id: u32,
    pub name: String,
    pub shape_type: String,
    pub material_id: u32,
    /// Cross-sectional area A.
    pub area: AreaM2,
    /// Optional rectangular/parametric section depth (bending around local y / SAP2000 T3) in meters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_m: Option<LengthMeter>,
    /// Optional rectangular/parametric section breadth/width (bending around local z / SAP2000 T2) in meters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breadth_m: Option<LengthMeter>,
    /// Effective shear area in local y direction Ay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shear_area_y: Option<AreaM2>,
    /// Effective shear area in local z direction Az.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shear_area_z: Option<AreaM2>,
    /// Second moment of area around local y axis Iy.
    pub moment_of_inertia_y: SecondMomentOfAreaM4,
    /// Second moment of area around local z axis Iz.
    pub moment_of_inertia_z: SecondMomentOfAreaM4,
    /// Torsional constant J.
    pub torsion_constant: SecondMomentOfAreaM4,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Nodal boundary support definitions with dimension-separated translational (`N/m`)
/// and rotational (`N·m/rad`) spring stiffnesses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralNodalSupport {
    pub id: u32,
    pub node_ids: Vec<u32>,
    pub translation_x: TranslationalDofBehavior,
    pub translation_y: TranslationalDofBehavior,
    pub translation_z: TranslationalDofBehavior,
    pub rotation_x: RotationalDofBehavior,
    pub rotation_y: RotationalDofBehavior,
    pub rotation_z: RotationalDofBehavior,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Member start/end hinge releases with dimension-separated translational (`N/m`)
/// and rotational (`N·m/rad`) release stiffnesses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralMemberHinge {
    pub id: u32,
    pub axial_x: TranslationalDofBehavior,
    pub shear_y: TranslationalDofBehavior,
    pub shear_z: TranslationalDofBehavior,
    pub torsion_x: RotationalDofBehavior,
    pub bending_y: RotationalDofBehavior,
    pub bending_z: RotationalDofBehavior,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Action classification for load cases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoadActionCategory {
    Permanent,
    Variable,
    Wind,
    Seismic,
    Snow,
    Temperature,
    Accidental,
    Other,
}

/// A structural load case definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralLoadCase {
    pub id: u32,
    pub name: String,
    pub action_category: LoadActionCategory,
    pub self_weight_active: bool,
    /// Acceleration multiplier vector for self-weight (e.g. [0.0, 0.0, -1.0] as dimensionless gravity factors).
    pub self_weight_factor: [FiniteFactor; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub static_analysis_setting_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Combination type classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CombinationType {
    Uls,
    Sls,
    Accidental,
    Seismic,
    Other,
}

/// Individual item in a load combination factoring a load case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LoadCombinationItem {
    pub load_case_id: u32,
    /// Dimensionless load combination multiplier.
    pub factor: FiniteFactor,
}

/// A structural load combination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralLoadCombination {
    pub id: u32,
    pub name: String,
    pub combination_type: CombinationType,
    pub items: Vec<LoadCombinationItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Load application direction for member loads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoadDirection {
    GlobalX,
    GlobalY,
    GlobalZ,
    LocalX,
    LocalY,
    LocalZ,
}

/// A concentrated 3D force applied at a structural node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralNodalForce {
    pub id: u32,
    pub load_case_id: u32,
    pub node_id: u32,
    pub fx: ForceN,
    pub fy: ForceN,
    pub fz: ForceN,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// A concentrated 3D moment applied at a structural node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralNodalMoment {
    pub id: u32,
    pub load_case_id: u32,
    pub node_id: u32,
    pub mx: MomentNm,
    pub my: MomentNm,
    pub mz: MomentNm,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// A uniform distributed line load applied along a 1D member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralMemberUniformLoad {
    pub id: u32,
    pub load_case_id: u32,
    pub member_id: u32,
    pub direction: LoadDirection,
    pub magnitude: ForcePerLengthNM,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Static analysis solver formulation type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StaticAnalysisType {
    /// 1st order geometrically linear analysis.
    GeometricallyLinear,
    /// 2nd order P-Delta geometric non-linear analysis.
    SecondOrderPDelta,
    /// 3rd order large deformation cable/membrane analysis.
    LargeDeformation,
}

/// Static analysis solver settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralStaticAnalysisSettings {
    pub id: u32,
    pub name: String,
    pub analysis_type: StaticAnalysisType,
    pub max_iterations: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Summary counts and bounding box of a structural model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralModelSummary {
    pub node_count: usize,
    pub line_count: usize,
    pub member_count: usize,
    pub material_count: usize,
    pub cross_section_count: usize,
    pub nodal_support_count: usize,
    pub member_hinge_count: usize,
    pub load_case_count: usize,
    pub load_combination_count: usize,
    pub static_analysis_settings_count: usize,
    pub nodal_force_count: usize,
    pub nodal_moment_count: usize,
    pub member_load_count: usize,
    /// [min_x, min_y, min_z, max_x, max_y, max_z] in meters.
    pub bounding_box_meters: Option<[f64; 6]>,
}

/// A complete, typed structural model representing geometry, properties, and loading.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralModel {
    pub metadata: StructuralModelMetadata,
    #[serde(default)]
    pub nodes: Vec<StructuralNode>,
    #[serde(default)]
    pub lines: Vec<StructuralLine>,
    #[serde(default)]
    pub members: Vec<StructuralMember>,
    #[serde(default)]
    pub materials: Vec<StructuralMaterial>,
    #[serde(default)]
    pub cross_sections: Vec<StructuralCrossSection>,
    #[serde(default)]
    pub nodal_supports: Vec<StructuralNodalSupport>,
    #[serde(default)]
    pub member_hinges: Vec<StructuralMemberHinge>,
    #[serde(default)]
    pub load_cases: Vec<StructuralLoadCase>,
    #[serde(default)]
    pub load_combinations: Vec<StructuralLoadCombination>,
    #[serde(default)]
    pub static_analysis_settings: Vec<StructuralStaticAnalysisSettings>,
    #[serde(default)]
    pub nodal_forces: Vec<StructuralNodalForce>,
    #[serde(default)]
    pub nodal_moments: Vec<StructuralNodalMoment>,
    #[serde(default)]
    pub member_loads: Vec<StructuralMemberUniformLoad>,
}

impl StructuralModel {
    /// Validates the internal consistency and referential integrity of the model.
    pub fn validate(&self) -> Result<(), StructuralValidationError> {
        // 0. Validate Metadata
        for (idx, &g) in self.metadata.gravity_direction.iter().enumerate() {
            if !g.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "metadata",
                    id: 0,
                    field: match idx {
                        0 => "gravity_direction_x",
                        1 => "gravity_direction_y",
                        _ => "gravity_direction_z",
                    },
                });
            }
        }
        if self.metadata.coordinate_system.trim().is_empty() {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "metadata",
                id: 0,
                reason: "Coordinate system identifier cannot be empty".to_string(),
            });
        }

        // 1. Validate Node IDs uniqueness and coordinates
        let mut node_set = BTreeSet::new();
        for node in &self.nodes {
            if !node_set.insert(node.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "node",
                    id: node.id,
                });
            }
            if !node.x.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "node",
                    id: node.id,
                    field: "x",
                });
            }
            if !node.y.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "node",
                    id: node.id,
                    field: "y",
                });
            }
            if !node.z.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "node",
                    id: node.id,
                    field: "z",
                });
            }
        }

        // 2. Validate Lines
        let mut line_set = BTreeSet::new();
        for line in &self.lines {
            if !line_set.insert(line.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "line",
                    id: line.id,
                });
            }
            if line.node_ids.len() < 2 {
                return Err(StructuralValidationError::LineFewerThanTwoNodes { id: line.id });
            }
            for &nid in &line.node_ids {
                if !node_set.contains(&nid) {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "line",
                        id: line.id,
                        target: "node",
                        target_id: nid,
                    });
                }
            }
        }

        // 3. Validate Materials
        let mut material_set = BTreeSet::new();
        for mat in &self.materials {
            if !material_set.insert(mat.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "material",
                    id: mat.id,
                });
            }
            if !mat.elastic_modulus.is_finite() || mat.elastic_modulus.value() <= 0.0 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "material",
                    id: mat.id,
                    field: "elastic_modulus",
                });
            }
            let nu = mat.poisson_ratio.value();
            if !nu.is_finite() || nu <= -1.0 || nu >= 0.5 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "material",
                    id: mat.id,
                    field: "poisson_ratio",
                });
            }
            if let Some(alpha) = &mat.thermal_expansion_coefficient {
                if !alpha.is_finite() {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "material",
                        id: mat.id,
                        field: "thermal_expansion_coefficient",
                    });
                }
            }
            if !mat.unit_weight.is_finite() || mat.unit_weight.value() <= 0.0 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "material",
                    id: mat.id,
                    field: "unit_weight",
                });
            }
            if let Some(rho) = &mat.density {
                if !rho.is_finite() || rho.value() <= 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "material",
                        id: mat.id,
                        field: "density",
                    });
                }
            }
            if let Some(g) = &mat.shear_modulus {
                if !g.is_finite() || g.value() <= 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "material",
                        id: mat.id,
                        field: "shear_modulus",
                    });
                }
            }
            if let Some(fy) = &mat.yield_strength {
                if !fy.is_finite() || fy.value() <= 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "material",
                        id: mat.id,
                        field: "yield_strength",
                    });
                }
            }
            if let Some(fu) = &mat.ultimate_strength {
                if !fu.is_finite() || fu.value() <= 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "material",
                        id: mat.id,
                        field: "ultimate_strength",
                    });
                }
            }
        }

        // 4. Validate Cross Sections
        let mut section_set = BTreeSet::new();
        for sec in &self.cross_sections {
            if !section_set.insert(sec.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "cross_section",
                    id: sec.id,
                });
            }
            if !material_set.contains(&sec.material_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "cross_section",
                    id: sec.id,
                    target: "material",
                    target_id: sec.material_id,
                });
            }
            if !sec.area.is_finite() || sec.area.value() <= 0.0 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "cross_section",
                    id: sec.id,
                    field: "area",
                });
            }
            if !sec.moment_of_inertia_y.is_finite() || sec.moment_of_inertia_y.value() <= 0.0 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "cross_section",
                    id: sec.id,
                    field: "moment_of_inertia_y",
                });
            }
            if !sec.moment_of_inertia_z.is_finite() || sec.moment_of_inertia_z.value() <= 0.0 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "cross_section",
                    id: sec.id,
                    field: "moment_of_inertia_z",
                });
            }
            if !sec.torsion_constant.is_finite() || sec.torsion_constant.value() <= 0.0 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "cross_section",
                    id: sec.id,
                    field: "torsion_constant",
                });
            }
            if let Some(ay) = &sec.shear_area_y {
                if !ay.is_finite() || ay.value() <= 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "cross_section",
                        id: sec.id,
                        field: "shear_area_y",
                    });
                }
            }
            if let Some(az) = &sec.shear_area_z {
                if !az.is_finite() || az.value() <= 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "cross_section",
                        id: sec.id,
                        field: "shear_area_z",
                    });
                }
            }
            if let Some(d) = &sec.depth_m {
                if !d.is_finite() || d.value() <= 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "cross_section",
                        id: sec.id,
                        field: "depth_m",
                    });
                }
            }
            if let Some(b) = &sec.breadth_m {
                if !b.is_finite() || b.value() <= 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "cross_section",
                        id: sec.id,
                        field: "breadth_m",
                    });
                }
            }
        }

        // 5. Validate Hinges
        let mut hinge_set = BTreeSet::new();
        for hinge in &self.member_hinges {
            if !hinge_set.insert(hinge.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "member_hinge",
                    id: hinge.id,
                });
            }
            for (rel, field) in [
                (hinge.axial_x, "axial_x"),
                (hinge.shear_y, "shear_y"),
                (hinge.shear_z, "shear_z"),
            ] {
                if let TranslationalDofBehavior::Spring(k) = rel {
                    if !k.is_finite() || k.value() <= 0.0 {
                        return Err(StructuralValidationError::NonFiniteValue {
                            entity: "member_hinge",
                            id: hinge.id,
                            field,
                        });
                    }
                }
            }
            for (rel, field) in [
                (hinge.torsion_x, "torsion_x"),
                (hinge.bending_y, "bending_y"),
                (hinge.bending_z, "bending_z"),
            ] {
                if let RotationalDofBehavior::Spring(k) = rel {
                    if !k.is_finite() || k.value() <= 0.0 {
                        return Err(StructuralValidationError::NonFiniteValue {
                            entity: "member_hinge",
                            id: hinge.id,
                            field,
                        });
                    }
                }
            }
        }

        // 6. Validate Members
        let mut member_set = BTreeSet::new();
        for member in &self.members {
            if !member_set.insert(member.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "member",
                    id: member.id,
                });
            }
            if !line_set.contains(&member.line_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "member",
                    id: member.id,
                    target: "line",
                    target_id: member.line_id,
                });
            }
            if !section_set.contains(&member.section_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "member",
                    id: member.id,
                    target: "cross_section",
                    target_id: member.section_id,
                });
            }
            if let Some(hid) = member.start_hinge_id {
                if !hinge_set.contains(&hid) {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "member",
                        id: member.id,
                        target: "member_hinge",
                        target_id: hid,
                    });
                }
            }
            if let Some(hid) = member.end_hinge_id {
                if !hinge_set.contains(&hid) {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "member",
                        id: member.id,
                        target: "member_hinge",
                        target_id: hid,
                    });
                }
            }
            if !member.rotation_angle_rad.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "member",
                    id: member.id,
                    field: "rotation_angle_rad",
                });
            }
        }

        // 7. Validate Nodal Supports
        let mut support_set = BTreeSet::new();
        for sup in &self.nodal_supports {
            if !support_set.insert(sup.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "nodal_support",
                    id: sup.id,
                });
            }
            if sup.node_ids.is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "nodal_support",
                    id: sup.id,
                    field: "node_ids",
                });
            }
            for &nid in &sup.node_ids {
                if !node_set.contains(&nid) {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "nodal_support",
                        id: sup.id,
                        target: "node",
                        target_id: nid,
                    });
                }
            }
            crate::surfaces_and_connections::validate_dof_set(
                "nodal_support",
                sup.id,
                [sup.translation_x, sup.translation_y, sup.translation_z],
                [sup.rotation_x, sup.rotation_y, sup.rotation_z],
            )?;
        }

        // 8. Validate Static Analysis Settings
        let mut setting_set = BTreeSet::new();
        for setting in &self.static_analysis_settings {
            if !setting_set.insert(setting.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "static_analysis_setting",
                    id: setting.id,
                });
            }
        }

        // 9. Validate Load Cases
        let mut lc_set = BTreeSet::new();
        for lc in &self.load_cases {
            if !lc_set.insert(lc.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "load_case",
                    id: lc.id,
                });
            }
            if let Some(sid) = lc.static_analysis_setting_id {
                if !setting_set.contains(&sid) {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "load_case",
                        id: lc.id,
                        target: "static_analysis_setting",
                        target_id: sid,
                    });
                }
            }
            for (idx, factor) in lc.self_weight_factor.iter().enumerate() {
                if !factor.value().is_finite() {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "load_case",
                        id: lc.id,
                        field: match idx {
                            0 => "self_weight_factor_x",
                            1 => "self_weight_factor_y",
                            _ => "self_weight_factor_z",
                        },
                    });
                }
            }
        }

        // 10. Validate Load Combinations
        let mut combo_set = BTreeSet::new();
        for combo in &self.load_combinations {
            if !combo_set.insert(combo.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "load_combination",
                    id: combo.id,
                });
            }
            if combo.items.is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "load_combination",
                    id: combo.id,
                    field: "items",
                });
            }
            for item in &combo.items {
                if !lc_set.contains(&item.load_case_id) {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "load_combination",
                        id: combo.id,
                        target: "load_case",
                        target_id: item.load_case_id,
                    });
                }
                if !item.factor.value().is_finite() {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "load_combination",
                        id: combo.id,
                        field: "item_factor",
                    });
                }
            }
        }

        // 11. Validate Nodal Forces
        let mut nodal_force_set = BTreeSet::new();
        for nf in &self.nodal_forces {
            if !nodal_force_set.insert(nf.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "nodal_force",
                    id: nf.id,
                });
            }
            if !lc_set.contains(&nf.load_case_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "nodal_force",
                    id: nf.id,
                    target: "load_case",
                    target_id: nf.load_case_id,
                });
            }
            if !node_set.contains(&nf.node_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "nodal_force",
                    id: nf.id,
                    target: "node",
                    target_id: nf.node_id,
                });
            }
            if !nf.fx.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "nodal_force",
                    id: nf.id,
                    field: "fx",
                });
            }
            if !nf.fy.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "nodal_force",
                    id: nf.id,
                    field: "fy",
                });
            }
            if !nf.fz.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "nodal_force",
                    id: nf.id,
                    field: "fz",
                });
            }
        }

        // 12. Validate Nodal Moments
        let mut nodal_moment_set = BTreeSet::new();
        for nm in &self.nodal_moments {
            if !nodal_moment_set.insert(nm.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "nodal_moment",
                    id: nm.id,
                });
            }
            if !lc_set.contains(&nm.load_case_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "nodal_moment",
                    id: nm.id,
                    target: "load_case",
                    target_id: nm.load_case_id,
                });
            }
            if !node_set.contains(&nm.node_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "nodal_moment",
                    id: nm.id,
                    target: "node",
                    target_id: nm.node_id,
                });
            }
            if !nm.mx.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "nodal_moment",
                    id: nm.id,
                    field: "mx",
                });
            }
            if !nm.my.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "nodal_moment",
                    id: nm.id,
                    field: "my",
                });
            }
            if !nm.mz.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "nodal_moment",
                    id: nm.id,
                    field: "mz",
                });
            }
        }

        // 13. Validate Member Loads
        let mut member_load_set = BTreeSet::new();
        for ml in &self.member_loads {
            if !member_load_set.insert(ml.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "member_load",
                    id: ml.id,
                });
            }
            if !lc_set.contains(&ml.load_case_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "member_load",
                    id: ml.id,
                    target: "load_case",
                    target_id: ml.load_case_id,
                });
            }
            if !member_set.contains(&ml.member_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "member_load",
                    id: ml.id,
                    target: "member",
                    target_id: ml.member_id,
                });
            }
            if !ml.magnitude.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "member_load",
                    id: ml.id,
                    field: "magnitude",
                });
            }
        }

        Ok(())
    }

    /// Computes summary statistics including bounding box for the model.
    pub fn summary(&self) -> StructuralModelSummary {
        let bounding_box_meters = if self.nodes.is_empty() {
            None
        } else {
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut min_z = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            let mut max_z = f64::NEG_INFINITY;

            for node in &self.nodes {
                let x = node.x.value();
                let y = node.y.value();
                let z = node.z.value();
                if x < min_x {
                    min_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if z < min_z {
                    min_z = z;
                }
                if x > max_x {
                    max_x = x;
                }
                if y > max_y {
                    max_y = y;
                }
                if z > max_z {
                    max_z = z;
                }
            }

            Some([min_x, min_y, min_z, max_x, max_y, max_z])
        };

        StructuralModelSummary {
            node_count: self.nodes.len(),
            line_count: self.lines.len(),
            member_count: self.members.len(),
            material_count: self.materials.len(),
            cross_section_count: self.cross_sections.len(),
            nodal_support_count: self.nodal_supports.len(),
            member_hinge_count: self.member_hinges.len(),
            load_case_count: self.load_cases.len(),
            load_combination_count: self.load_combinations.len(),
            static_analysis_settings_count: self.static_analysis_settings.len(),
            nodal_force_count: self.nodal_forces.len(),
            nodal_moment_count: self.nodal_moments.len(),
            member_load_count: self.member_loads.len(),
            bounding_box_meters,
        }
    }

    /// Computes a deterministic SHA-256 digest of the canonical serialized structural model.
    pub fn canonical_sha256(&self) -> Result<String, String> {
        let bytes = serde_json::to_vec(self)
            .map_err(|e| format!("Failed to serialize StructuralModel for canonical hash: {e}"))?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        Ok(hex::encode(hasher.finalize()))
    }
}
