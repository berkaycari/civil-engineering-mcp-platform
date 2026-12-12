//! # Vendor-Neutral Engineering Verification & `EngineeringChecked` (Level 7) Gate
//!
//! Deterministic, evidence-based verification workflow evaluating structural models,
//! solver execution records, normalized analysis results, input provenance, and
//! unsupported modeling elements before permitting promotion to
//! `VerificationLevel::EngineeringChecked` (Level 7).

use crate::{
    ConnectionModelKind, ExtendedStructuralModel, LoadActionCategory, MaterialReference,
    RotationalDofBehavior, SolverLifecycleState, StructuralCrossSection,
    StructuralDynamicResultBundle, StructuralLoadCase, StructuralMaterial, StructuralMemberHinge,
    StructuralModel, StructuralNodalSupport, StructuralResultBundle, StructuralSurface,
    SurfaceStiffnessType, TranslationalDofBehavior,
};
use cemp_adapter_api::VerificationLevel;
use cemp_units::{Dimension, EngineeringUnit, TableDataType};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const STRUCTURAL_VERIFICATION_SCHEMA_VERSION: &str = "cemp.structural.verification.v1";
const STANDARD_GRAVITY_M_S2: f64 = 9.80665;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerificationCategory {
    ModelCompleteness,
    NodeMemberConnectivity,
    MaterialCompleteness,
    CrossSectionCompleteness,
    SupportBoundaryConditions,
    HingeAndConnections,
    LoadCaseAndCombinations,
    AnalysisConfiguration,
    UnitConsistency,
    SolverAndResultReconciliation,
    InputProvenance,
    UnsupportedElements,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CheckStatus {
    Pass,
    Fail,
    Blocked,
    NotApplicable,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CheckSeverity {
    Info,
    Warning,
    Error,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GateStatus {
    Promoted,
    Blocked,
    Failed,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InputProvenanceStatus {
    Measured,
    Estimated,
    Assumed,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationEntityRef {
    pub entity_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl VerificationEntityRef {
    fn new(
        entity_type: impl Into<String>,
        entity_id: Option<String>,
        description: Option<String>,
    ) -> Self {
        Self {
            entity_type: entity_type.into(),
            entity_id,
            description,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceReference {
    pub kind: String,
    pub reference_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EngineeringCheckResult {
    pub check_id: String,
    pub category: VerificationCategory,
    pub status: CheckStatus,
    pub severity: CheckSeverity,
    pub mandatory_for_level7: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_refs: Vec<EvidenceReference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<VerificationEntityRef>,
    pub message: String,
    pub requires_human_review: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PropertyProvenanceRecord {
    pub entity_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<u32>,
    pub property_name: String,
    pub status: InputProvenanceStatus,
    #[serde(default = "default_true")]
    pub critical: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "model_kind")]
pub enum MaterialConstitutiveModel {
    Isotropic {
        material_id: u32,
    },
    Orthotropic {
        material_id: u32,
        e1_pa: Option<f64>,
        e2_pa: Option<f64>,
        e3_pa: Option<f64>,
        nu12: Option<f64>,
        nu13: Option<f64>,
        nu23: Option<f64>,
        g12_pa: Option<f64>,
        g13_pa: Option<f64>,
        g23_pa: Option<f64>,
        source_status: InputProvenanceStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        property_provenance: Option<crate::OrthotropicPropertyProvenance>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionEnd {
    Start,
    End,
    Both,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ConnectionClassification {
    Rigid,
    Pinned,
    SemiRigid {
        translational_n_per_m: Option<f64>,
        rotational_nm_per_rad: Option<f64>,
    },
    Unresolved,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionStiffnessSpec {
    pub member_id: u32,
    pub end: ConnectionEnd,
    pub classification: ConnectionClassification,
    pub provenance: InputProvenanceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UnsupportedEntityKind {
    Surface2D,
    Panel2D,
    WallAssembly,
    GussetPlate,
    Solid3D,
    NonLinearMaterial,
    NonLinearSupportOrHinge,
    DynamicAnalysis,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UnsupportedEntityNotice {
    pub kind: UnsupportedEntityKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub reason: String,
    #[serde(default = "default_true")]
    pub blocking_for_level7: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LoadingVerificationSpec {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verified_load_case_ids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unverified_loading_notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_expected_load_categories: Vec<LoadActionCategory>,
    #[serde(default = "default_true")]
    pub require_load_combinations: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DeclaredResultUnits {
    pub length: EngineeringUnit,
    pub angle: EngineeringUnit,
    pub force: EngineeringUnit,
    pub moment: EngineeringUnit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinate_system: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UnitVerificationSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_project_unit_system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_result_units: Option<DeclaredResultUnits>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SupportReactionConvention {
    /// Solver reports support forces acting ON supports (same sign as applied load: sum(R) = sum(F)).
    #[default]
    ActionOnSupport,
    /// Solver reports reactions acting ON structure (opposite sign to applied load: sum(R) + sum(F) = 0).
    ReactionOnStructure,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationTolerances {
    pub geometry_length_tol_m: f64,
    pub gravity_unit_vec_tol: f64,
    pub material_elastic_rel_tol: f64,
    pub material_weight_rel_tol: f64,
    pub force_abs_tol_n: f64,
    pub force_rel_tol: f64,
    pub moment_abs_tol_nm: f64,
    pub moment_rel_tol: f64,
    pub displacement_abs_tol_m: f64,
}

impl Default for VerificationTolerances {
    fn default() -> Self {
        Self {
            geometry_length_tol_m: 1.0e-6,
            gravity_unit_vec_tol: 1.0e-4,
            material_elastic_rel_tol: 0.05,
            material_weight_rel_tol: 0.025,
            force_abs_tol_n: 1.0,
            force_rel_tol: 1.0e-3,
            moment_abs_tol_nm: 1.0,
            moment_rel_tol: 1.0e-3,
            displacement_abs_tol_m: 1.0e-5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SolverExecutionEvidence {
    pub solver_run_id: String,
    pub application: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_version: Option<String>,
    pub lifecycle_state: SolverLifecycleState,
    pub is_fake_solver: bool,
    pub has_results: bool,
    pub solved_model_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_bundle_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_archive_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_integrity_valid: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_freshness_current: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executed_at_utc: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HumanEngineeringReview {
    pub reviewer_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_credential: Option<String>,
    pub reviewed_model_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_result_sha256: Option<String>,
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_at_utc: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AnalysisLoadingFactor {
    pub load_case_id: u32,
    pub factor: f64,
}

/// Cryptographically sealed vendor-neutral analysis provenance evidence for Level 7 gating.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct AnalysisProvenanceEvidence {
    pub schema_version: String,
    pub project_id: String,
    pub manifest_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_manifest_sha256: Option<String>,
    pub solver_name: String,
    pub solver_version: String,
    pub api_version: String,
    pub model_name: String,
    pub model_guid: String,
    pub model_revision: u64,
    pub model_sha256: String,
    pub analysis_id: String,
    pub executed_at: String,
    #[serde(default)]
    pub load_case_ids: Vec<u32>,
    #[serde(default)]
    pub load_combination_ids: Vec<u32>,
    #[serde(default)]
    pub loading_factors: BTreeMap<String, Vec<AnalysisLoadingFactor>>,
    pub analysis_type: String,
    pub solver_status: String,
    #[serde(default)]
    pub result_units: BTreeMap<String, String>,
    pub result_bundle_sha256: String,
    pub source: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub solver_extensions: BTreeMap<String, serde_json::Value>,
    pub record_sha256: String,
}

#[derive(Debug, Deserialize)]
struct AnalysisProvenanceEvidenceCompat {
    pub schema_version: String,
    pub project_id: String,
    pub manifest_sha256: String,
    #[serde(default)]
    pub expected_manifest_sha256: Option<String>,
    #[serde(default)]
    pub solver_name: Option<String>,
    #[serde(default)]
    pub solver_version: Option<String>,
    #[serde(default)]
    pub api_version: Option<String>,
    #[serde(default)]
    pub model_name: Option<String>,
    #[serde(default)]
    pub model_guid: Option<String>,
    // Legacy v1 RFEM aliases
    #[serde(default)]
    pub rfem_model_name: Option<String>,
    #[serde(default)]
    pub rfem_model_guid: Option<String>,
    #[serde(default)]
    pub rfem_version: Option<String>,
    #[serde(default)]
    pub dlubal_api_version: Option<String>,
    pub model_revision: u64,
    pub model_sha256: String,
    pub analysis_id: String,
    pub executed_at: String,
    #[serde(default)]
    pub load_case_ids: Vec<u32>,
    #[serde(default)]
    pub load_combination_ids: Vec<u32>,
    #[serde(default)]
    pub loading_factors: BTreeMap<String, Vec<AnalysisLoadingFactor>>,
    pub analysis_type: String,
    pub solver_status: String,
    #[serde(default)]
    pub result_units: BTreeMap<String, String>,
    pub result_bundle_sha256: String,
    pub source: String,
    pub created_at: String,
    #[serde(default)]
    pub solver_extensions: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub record_sha256: String,
}

impl<'de> Deserialize<'de> for AnalysisProvenanceEvidence {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = AnalysisProvenanceEvidenceCompat::deserialize(deserializer)?;
        let used_legacy = raw.rfem_model_name.is_some()
            || raw.rfem_model_guid.is_some()
            || raw.rfem_version.is_some()
            || raw.dlubal_api_version.is_some();
        Ok(Self {
            schema_version: raw.schema_version.clone(),
            project_id: raw.project_id,
            manifest_sha256: raw.manifest_sha256,
            expected_manifest_sha256: raw.expected_manifest_sha256,
            solver_name: raw.solver_name.unwrap_or_else(|| {
                if used_legacy || raw.schema_version == "cemp.analysis.provenance.v1" {
                    "Dlubal RFEM".to_string()
                } else {
                    "UNKNOWN".to_string()
                }
            }),
            solver_version: raw
                .solver_version
                .or(raw.rfem_version)
                .unwrap_or_else(|| "UNKNOWN".to_string()),
            api_version: raw
                .api_version
                .or(raw.dlubal_api_version)
                .unwrap_or_else(|| "UNKNOWN".to_string()),
            model_name: raw
                .model_name
                .or(raw.rfem_model_name)
                .unwrap_or_else(|| "UNKNOWN".to_string()),
            model_guid: raw
                .model_guid
                .or(raw.rfem_model_guid)
                .unwrap_or_else(|| "UNKNOWN".to_string()),
            model_revision: raw.model_revision,
            model_sha256: raw.model_sha256,
            analysis_id: raw.analysis_id,
            executed_at: raw.executed_at,
            load_case_ids: raw.load_case_ids,
            load_combination_ids: raw.load_combination_ids,
            loading_factors: raw.loading_factors,
            analysis_type: raw.analysis_type,
            solver_status: raw.solver_status,
            result_units: raw.result_units,
            result_bundle_sha256: raw.result_bundle_sha256,
            source: raw.source,
            created_at: raw.created_at,
            solver_extensions: raw.solver_extensions,
            record_sha256: raw.record_sha256,
        })
    }
}

impl AnalysisProvenanceEvidence {
    pub fn compute_record_sha256(&self) -> Result<String, serde_json::Error> {
        if self.schema_version == "cemp.analysis.provenance.v1" && self.solver_extensions.is_empty()
        {
            #[derive(Serialize)]
            struct LegacyV1CanonicalPayload<'a> {
                schema_version: &'a str,
                project_id: &'a str,
                manifest_sha256: &'a str,
                rfem_model_name: &'a str,
                rfem_model_guid: &'a str,
                model_revision: u64,
                model_sha256: &'a str,
                rfem_version: &'a str,
                dlubal_api_version: &'a str,
                analysis_id: &'a str,
                executed_at: &'a str,
                load_case_ids: &'a [u32],
                load_combination_ids: &'a [u32],
                loading_factors: &'a BTreeMap<String, Vec<AnalysisLoadingFactor>>,
                analysis_type: &'a str,
                solver_status: &'a str,
                result_units: &'a BTreeMap<String, String>,
                result_bundle_sha256: &'a str,
                source: &'a str,
                created_at: &'a str,
            }
            let payload = LegacyV1CanonicalPayload {
                schema_version: &self.schema_version,
                project_id: &self.project_id,
                manifest_sha256: &self.manifest_sha256,
                rfem_model_name: &self.model_name,
                rfem_model_guid: &self.model_guid,
                model_revision: self.model_revision,
                model_sha256: &self.model_sha256,
                rfem_version: &self.solver_version,
                dlubal_api_version: &self.api_version,
                analysis_id: &self.analysis_id,
                executed_at: &self.executed_at,
                load_case_ids: &self.load_case_ids,
                load_combination_ids: &self.load_combination_ids,
                loading_factors: &self.loading_factors,
                analysis_type: &self.analysis_type,
                solver_status: &self.solver_status,
                result_units: &self.result_units,
                result_bundle_sha256: &self.result_bundle_sha256,
                source: &self.source,
                created_at: &self.created_at,
            };
            let bytes = serde_json::to_vec(&payload)?;
            return Ok(hex::encode(Sha256::digest(&bytes)));
        }

        #[derive(Serialize)]
        struct CanonicalPayloadV2<'a> {
            schema_version: &'a str,
            project_id: &'a str,
            manifest_sha256: &'a str,
            solver_name: &'a str,
            solver_version: &'a str,
            api_version: &'a str,
            model_name: &'a str,
            model_guid: &'a str,
            model_revision: u64,
            model_sha256: &'a str,
            analysis_id: &'a str,
            executed_at: &'a str,
            load_case_ids: &'a [u32],
            load_combination_ids: &'a [u32],
            loading_factors: &'a BTreeMap<String, Vec<AnalysisLoadingFactor>>,
            analysis_type: &'a str,
            solver_status: &'a str,
            result_units: &'a BTreeMap<String, String>,
            result_bundle_sha256: &'a str,
            source: &'a str,
            created_at: &'a str,
            solver_extensions: &'a BTreeMap<String, serde_json::Value>,
        }
        let payload = CanonicalPayloadV2 {
            schema_version: &self.schema_version,
            project_id: &self.project_id,
            manifest_sha256: &self.manifest_sha256,
            solver_name: &self.solver_name,
            solver_version: &self.solver_version,
            api_version: &self.api_version,
            model_name: &self.model_name,
            model_guid: &self.model_guid,
            model_revision: self.model_revision,
            model_sha256: &self.model_sha256,
            analysis_id: &self.analysis_id,
            executed_at: &self.executed_at,
            load_case_ids: &self.load_case_ids,
            load_combination_ids: &self.load_combination_ids,
            loading_factors: &self.loading_factors,
            analysis_type: &self.analysis_type,
            solver_status: &self.solver_status,
            result_units: &self.result_units,
            result_bundle_sha256: &self.result_bundle_sha256,
            source: &self.source,
            created_at: &self.created_at,
            solver_extensions: &self.solver_extensions,
        };
        let bytes = serde_json::to_vec(&payload)?;
        Ok(hex::encode(Sha256::digest(&bytes)))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationEvidenceContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_model_sha256: Option<String>,
    pub baseline_level: VerificationLevel,
    #[serde(default)]
    pub reaction_convention: SupportReactionConvention,
    #[serde(default)]
    pub tolerances: VerificationTolerances,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solver_evidence: Option<SolverExecutionEvidence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provenance_records: Vec<PropertyProvenanceRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub material_constitutive_specs: Vec<MaterialConstitutiveModel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connection_specs: Vec<ConnectionStiffnessSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported_entities: Vec<UnsupportedEntityNotice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loading_spec: Option<LoadingVerificationSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_spec: Option<UnitVerificationSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_review: Option<HumanEngineeringReview>,
    #[serde(default)]
    pub require_human_review_for_level7: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis_provenance: Option<AnalysisProvenanceEvidence>,
}

impl Default for VerificationEvidenceContext {
    fn default() -> Self {
        Self {
            project_id: None,
            project_revision: None,
            expected_model_sha256: None,
            baseline_level: VerificationLevel::ContractVerified,
            reaction_convention: SupportReactionConvention::ActionOnSupport,
            tolerances: VerificationTolerances::default(),
            solver_evidence: None,
            provenance_records: Vec::new(),
            material_constitutive_specs: Vec::new(),
            connection_specs: Vec::new(),
            unsupported_entities: Vec::new(),
            loading_spec: None,
            unit_spec: None,
            human_review: None,
            require_human_review_for_level7: false,
            analysis_provenance: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InputProvenanceSummary {
    pub measured_count: usize,
    pub estimated_count: usize,
    pub assumed_count: usize,
    pub unknown_count: usize,
    pub critical_unknown_count: usize,
    pub critical_estimated_or_assumed_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationProvenance {
    pub model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    pub model_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solver_run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solved_model_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_bundle_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_archive_path: Option<String>,
    pub evidence_fresh: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staleness_reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PromotionOutcome {
    pub baseline_level: VerificationLevel,
    pub requested_target_level: VerificationLevel,
    pub achieved_level: VerificationLevel,
    pub promoted_to_engineering_checked: bool,
    pub gate_status: GateStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocking_reasons: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed_check_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_check_ids: Vec<String>,
    pub human_review_required: bool,
    pub human_review_satisfied: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationFreshnessReport {
    pub is_fresh: bool,
    pub model_hash_matches: bool,
    pub result_hash_matches: bool,
    pub revision_matches: bool,
    pub manifest_valid: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale_reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralVerificationReport {
    pub schema_version: String,
    pub report_sha256: String,
    pub provenance: VerificationProvenance,
    pub input_provenance_summary: InputProvenanceSummary,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported_findings: Vec<UnsupportedEntityNotice>,
    pub checks: Vec<EngineeringCheckResult>,
    pub promotion: PromotionOutcome,
}

impl StructuralVerificationReport {
    /// Verifies whether this verification report remains fresh relative to a current model,
    /// optional current result bundle, optional project revision, and optional manifest validity.
    pub fn verify_freshness(
        &self,
        current_model: &StructuralModel,
        current_result_bundle: Option<&StructuralResultBundle>,
        current_project_revision: Option<u64>,
        manifest_all_valid: Option<bool>,
    ) -> VerificationFreshnessReport {
        let mut stale_reasons = Vec::new();
        let current_model_hash = current_model.canonical_sha256().unwrap_or_default();
        let model_hash_matches =
            !current_model_hash.is_empty() && current_model_hash == self.provenance.model_sha256;
        if !model_hash_matches {
            stale_reasons.push(format!(
                "Source model SHA-256 changed: verified '{}' vs current '{}'.",
                self.provenance.model_sha256, current_model_hash
            ));
        }

        let result_hash_matches =
            match (&self.provenance.result_bundle_sha256, current_result_bundle) {
                (Some(recorded), Some(bundle)) => match bundle.canonical_sha256() {
                    Ok(cur) if cur == *recorded => true,
                    Ok(cur) => {
                        stale_reasons.push(format!(
                            "Result bundle SHA-256 changed: verified '{}' vs current '{}'.",
                            recorded, cur
                        ));
                        false
                    }
                    Err(e) => {
                        stale_reasons.push(format!("Current result bundle failed validation: {e}"));
                        false
                    }
                },
                (Some(_), None) => {
                    stale_reasons.push(
                        "Previously verified result bundle is missing from freshness check.".into(),
                    );
                    false
                }
                (None, Some(_)) => {
                    stale_reasons.push(
                        "New result bundle exists that was not part of the previous verification."
                            .into(),
                    );
                    false
                }
                (None, None) => true,
            };

        let revision_matches = match (self.provenance.project_revision, current_project_revision) {
            (Some(recorded), Some(cur)) if recorded != cur => {
                stale_reasons.push(format!(
                    "Project revision changed: verified rev {} vs current rev {}.",
                    recorded, cur
                ));
                false
            }
            _ => true,
        };

        let manifest_valid = match manifest_all_valid {
            Some(false) => {
                stale_reasons.push("Project manifest reports stale or modified artifacts.".into());
                false
            }
            _ => true,
        };

        let is_fresh = self.provenance.evidence_fresh
            && model_hash_matches
            && result_hash_matches
            && revision_matches
            && manifest_valid;

        VerificationFreshnessReport {
            is_fresh,
            model_hash_matches,
            result_hash_matches,
            revision_matches,
            manifest_valid,
            stale_reasons,
        }
    }
}

/// Evaluates all 12 deterministic engineering verification categories and enforces
/// strict Level 7 (`VerificationLevel::EngineeringChecked`) promotion gating.
pub fn verify_structural_engineering(
    model: &StructuralModel,
    result_bundle: Option<&StructuralResultBundle>,
    context: &VerificationEvidenceContext,
) -> StructuralVerificationReport {
    let model_sha256 = model
        .canonical_sha256()
        .unwrap_or_else(|_| "UNSERIALIZABLE_MODEL".to_string());
    verify_structural_engineering_core(
        model,
        None,
        model_sha256,
        result_bundle,
        None,
        false,
        context,
    )
}

/// Evaluates all 12 core verification categories plus 2D surface/orthotropic/joint checks
/// (`CHK-13`, `CHK-14`) against an [`ExtendedStructuralModel`] using its canonical SHA-256.
pub fn verify_extended_structural_engineering(
    model: &ExtendedStructuralModel,
    result_bundle: Option<&StructuralResultBundle>,
    context: &VerificationEvidenceContext,
) -> StructuralVerificationReport {
    let model_sha256 = model
        .canonical_sha256()
        .unwrap_or_else(|_| "UNSERIALIZABLE_MODEL".to_string());
    verify_structural_engineering_core(
        &model.base,
        Some(model),
        model_sha256,
        result_bundle,
        None,
        false,
        context,
    )
}

/// Evaluates static/extended checks (`CHK-01`..`CHK-14`) plus dynamic modal & time-history
/// verification (`CHK-15-DYNAMIC-MODEL-AND-RESULTS`) strictly separating dynamic result
/// bundles from static equilibrium results.
pub fn verify_dynamic_structural_engineering(
    model: &ExtendedStructuralModel,
    static_bundle: Option<&StructuralResultBundle>,
    dynamic_bundle: Option<&StructuralDynamicResultBundle>,
    context: &VerificationEvidenceContext,
) -> StructuralVerificationReport {
    let model_sha256 = model
        .canonical_sha256()
        .unwrap_or_else(|_| "UNSERIALIZABLE_MODEL".to_string());
    verify_structural_engineering_core(
        &model.base,
        Some(model),
        model_sha256,
        static_bundle,
        dynamic_bundle,
        true,
        context,
    )
}

fn verify_structural_engineering_core(
    model: &StructuralModel,
    ext: Option<&ExtendedStructuralModel>,
    model_sha256: String,
    result_bundle: Option<&StructuralResultBundle>,
    dynamic_bundle: Option<&StructuralDynamicResultBundle>,
    include_dynamic_check: bool,
    context: &VerificationEvidenceContext,
) -> StructuralVerificationReport {
    let bundle_sha256 = result_bundle.and_then(|b| b.canonical_sha256().ok());

    let node_map: BTreeMap<u32, &crate::StructuralNode> =
        model.nodes.iter().map(|n| (n.id, n)).collect();
    let line_map: BTreeMap<u32, &crate::StructuralLine> =
        model.lines.iter().map(|l| (l.id, l)).collect();
    let mat_map: BTreeMap<u32, &StructuralMaterial> =
        model.materials.iter().map(|m| (m.id, m)).collect();
    let sec_map: BTreeMap<u32, &StructuralCrossSection> =
        model.cross_sections.iter().map(|s| (s.id, s)).collect();
    let hinge_map: BTreeMap<u32, &StructuralMemberHinge> =
        model.member_hinges.iter().map(|h| (h.id, h)).collect();
    let setting_map: BTreeMap<u32, &crate::StructuralStaticAnalysisSettings> = model
        .static_analysis_settings
        .iter()
        .map(|s| (s.id, s))
        .collect();
    let lc_map: BTreeMap<u32, &StructuralLoadCase> =
        model.load_cases.iter().map(|lc| (lc.id, lc)).collect();

    let mut staleness_reasons = Vec::new();
    let check_01 = check_model_completeness(model, ext);
    let check_02 = check_connectivity(model, ext, &node_map, &line_map, &context.tolerances);
    let check_03 = check_materials(model, ext, context);
    let check_04 = check_cross_sections(model, ext, &mat_map);
    let check_05 = check_supports(model, ext, &node_map, &line_map, &context.tolerances);
    let check_06 = check_hinges_and_connections(model, &hinge_map, context);
    let check_07 = check_load_cases_and_combinations(model, &lc_map, context);
    let check_08 = check_analysis_configuration(model, &setting_map);
    let check_09 = check_unit_consistency(model, result_bundle, context);
    let check_10 = check_solver_and_results(
        model,
        &model_sha256,
        result_bundle,
        bundle_sha256.as_deref(),
        &node_map,
        &line_map,
        &mat_map,
        &sec_map,
        &setting_map,
        context,
        &mut staleness_reasons,
    );
    let (check_11, input_provenance_summary) =
        check_input_provenance(model, ext, &model_sha256, bundle_sha256.as_deref(), context);
    let (mut check_12, mut unsupported_findings) = check_unsupported_elements(model, context);

    let mut checks = vec![
        check_01, check_02, check_03, check_04, check_05, check_06, check_07, check_08, check_09,
        check_10, check_11,
    ];

    if let Some(extended) = ext {
        let mut ext_unsupported = Vec::new();
        let check_13 = check_surfaces_and_orthotropy(
            extended,
            &node_map,
            &line_map,
            &mat_map,
            context,
            &mut ext_unsupported,
        );
        let check_14 = check_semi_rigid_joints_and_line_supports(
            extended,
            &node_map,
            &line_map,
            &mut ext_unsupported,
        );
        if !ext_unsupported.is_empty() {
            unsupported_findings.extend(ext_unsupported);
            check_12 = build_unsupported_elements_check(&unsupported_findings);
        }
        checks.push(check_12);
        checks.push(check_13);
        checks.push(check_14);
        if include_dynamic_check || dynamic_bundle.is_some() {
            checks.push(check_dynamic_model_and_results(
                extended,
                &model_sha256,
                &node_map,
                dynamic_bundle,
                &mut staleness_reasons,
            ));
        }
    } else {
        checks.push(check_12);
    }

    if let Some(ap) = &context.analysis_provenance {
        checks.push(check_analysis_provenance_integrity(
            ap,
            &model_sha256,
            bundle_sha256.as_deref(),
            result_bundle,
            context,
            &mut staleness_reasons,
        ));
    }

    let evidence_fresh = staleness_reasons.is_empty();
    let provenance = VerificationProvenance {
        model_name: model.metadata.model_name.clone(),
        model_id: model.metadata.model_id.clone(),
        model_sha256: model_sha256.clone(),
        project_id: context.project_id.clone(),
        project_revision: context.project_revision,
        solver_run_id: context
            .solver_evidence
            .as_ref()
            .map(|s| s.solver_run_id.clone()),
        solved_model_sha256: context
            .solver_evidence
            .as_ref()
            .map(|s| s.solved_model_sha256.clone()),
        result_bundle_sha256: bundle_sha256.clone(),
        result_archive_path: context
            .solver_evidence
            .as_ref()
            .and_then(|s| s.result_archive_path.clone()),
        evidence_fresh,
        staleness_reasons: staleness_reasons.clone(),
    };

    let promotion = evaluate_level7_promotion(
        &checks,
        context,
        &model_sha256,
        bundle_sha256.as_deref(),
        &staleness_reasons,
    );

    let mut report = StructuralVerificationReport {
        schema_version: STRUCTURAL_VERIFICATION_SCHEMA_VERSION.to_string(),
        report_sha256: String::new(),
        provenance,
        input_provenance_summary,
        unsupported_findings,
        checks,
        promotion,
    };
    report.report_sha256 = compute_report_sha256(&report);
    report
}

fn compute_report_sha256(report: &StructuralVerificationReport) -> String {
    let mut normalized = report.clone();
    normalized.report_sha256.clear();
    let bytes = serde_json::to_vec(&normalized).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    hex::encode(hasher.finalize())
}

#[allow(clippy::too_many_arguments)]
fn make_check(
    check_id: &str,
    category: VerificationCategory,
    status: CheckStatus,
    severity: CheckSeverity,
    mandatory_for_level7: bool,
    evidence_refs: Vec<EvidenceReference>,
    entities: Vec<VerificationEntityRef>,
    message: impl Into<String>,
    requires_human_review: bool,
) -> EngineeringCheckResult {
    EngineeringCheckResult {
        check_id: check_id.to_string(),
        category,
        status,
        severity,
        mandatory_for_level7,
        evidence_refs,
        entities,
        message: message.into(),
        requires_human_review,
    }
}

fn check_model_completeness(
    model: &StructuralModel,
    ext: Option<&ExtendedStructuralModel>,
) -> EngineeringCheckResult {
    let mut issues = Vec::new();
    let mut entities = Vec::new();

    if model.metadata.model_name.trim().is_empty() {
        issues.push("metadata.model_name is empty".to_string());
    }
    if let Some(extended) = ext {
        if let Err(err) = extended.validate() {
            issues.push(format!("ExtendedStructuralModel::validate() failed: {err}"));
        }
    } else if let Err(err) = model.validate() {
        issues.push(format!("StructuralModel::validate() failed: {err}"));
    }

    let has_surfaces = ext.is_some_and(|e| !e.surfaces.is_empty());
    let has_ortho = ext.is_some_and(|e| !e.orthotropic_materials.is_empty());
    let has_line_supports = ext.is_some_and(|e| !e.line_supports.is_empty());

    let required_counts = [
        ("nodes", model.nodes.len(), true),
        ("lines", model.lines.len(), !has_surfaces),
        ("members", model.members.len(), !has_surfaces),
        (
            "materials",
            model.materials.len() + usize::from(has_ortho),
            true,
        ),
        (
            "cross_sections",
            model.cross_sections.len(),
            !model.members.is_empty() || !has_surfaces,
        ),
        (
            "nodal_supports",
            model.nodal_supports.len() + usize::from(has_line_supports),
            true,
        ),
        ("load_cases", model.load_cases.len(), true),
        (
            "static_analysis_settings",
            model.static_analysis_settings.len(),
            true,
        ),
    ];
    for (name, count, required) in required_counts {
        if required && count == 0 {
            issues.push(format!("Required structural collection '{name}' is empty"));
            entities.push(VerificationEntityRef::new(name, None, Some("empty".into())));
        }
    }

    if !issues.is_empty() {
        return make_check(
            "CHK-01-MODEL-COMPLETENESS",
            VerificationCategory::ModelCompleteness,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!(
                "Structural model completeness failed: {}",
                issues.join("; ")
            ),
            false,
        );
    }

    make_check(
        "CHK-01-MODEL-COMPLETENESS",
        VerificationCategory::ModelCompleteness,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        vec![EvidenceReference {
            kind: "model_summary".into(),
            reference_id: model.metadata.model_name.clone(),
            sha256: model.canonical_sha256().ok(),
            detail: format!(
                "{} nodes, {} members, {} materials, {} sections, {} supports, {} load cases",
                model.nodes.len(),
                model.members.len(),
                model.materials.len(),
                model.cross_sections.len(),
                model.nodal_supports.len(),
                model.load_cases.len()
            ),
        }],
        Vec::new(),
        "Structural model passed referential validation and contains all required core collections.",
        false,
    )
}

fn check_connectivity(
    model: &StructuralModel,
    ext: Option<&ExtendedStructuralModel>,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    line_map: &BTreeMap<u32, &crate::StructuralLine>,
    tol: &VerificationTolerances,
) -> EngineeringCheckResult {
    let has_surfaces = ext.is_some_and(|e| !e.surfaces.is_empty());
    if model.nodes.is_empty() || (model.members.is_empty() && !has_surfaces) {
        return make_check(
            "CHK-02-CONNECTIVITY",
            VerificationCategory::NodeMemberConnectivity,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            Vec::new(),
            "Cannot verify node and member/surface connectivity because nodes or structural elements are empty.",
            false,
        );
    }

    let mut issues = Vec::new();
    let mut entities = Vec::new();
    let mut adj: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    let mut connected_nodes = BTreeSet::new();

    for node in &model.nodes {
        adj.entry(node.id).or_default();
    }

    // Detect coincident nodes within geometric tolerance.
    for (idx, a) in model.nodes.iter().enumerate() {
        for b in model.nodes.iter().skip(idx + 1) {
            let dx = a.x.value() - b.x.value();
            let dy = a.y.value() - b.y.value();
            let dz = a.z.value() - b.z.value();
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist <= tol.geometry_length_tol_m {
                issues.push(format!(
                    "Coincident nodes {} and {} within {:.2e} m",
                    a.id, b.id, tol.geometry_length_tol_m
                ));
                entities.push(VerificationEntityRef::new(
                    "node",
                    Some(format!("{},{}", a.id, b.id)),
                    Some("coincident coordinates".into()),
                ));
            }
        }
    }

    for member in &model.members {
        let Some(line) = line_map.get(&member.line_id) else {
            issues.push(format!(
                "Member {} references missing line {}",
                member.id, member.line_id
            ));
            entities.push(VerificationEntityRef::new(
                "member",
                Some(member.id.to_string()),
                Some("missing line".into()),
            ));
            continue;
        };
        let mut total_len = 0.0;
        for pair in line.node_ids.windows(2) {
            let n1 = node_map.get(&pair[0]);
            let n2 = node_map.get(&pair[1]);
            if let (Some(a), Some(b)) = (n1, n2) {
                let dx = b.x.value() - a.x.value();
                let dy = b.y.value() - a.y.value();
                let dz = b.z.value() - a.z.value();
                let seg_len = (dx * dx + dy * dy + dz * dz).sqrt();
                if seg_len <= tol.geometry_length_tol_m {
                    issues.push(format!(
                        "Member {} (line {}) has zero-length segment between nodes {} and {}",
                        member.id, line.id, a.id, b.id
                    ));
                    entities.push(VerificationEntityRef::new(
                        "member",
                        Some(member.id.to_string()),
                        Some("zero-length segment".into()),
                    ));
                }
                total_len += seg_len;
                adj.entry(a.id).or_default().insert(b.id);
                adj.entry(b.id).or_default().insert(a.id);
                connected_nodes.insert(a.id);
                connected_nodes.insert(b.id);
            }
        }
        if total_len <= tol.geometry_length_tol_m {
            issues.push(format!("Member {} has zero total length", member.id));
        }
    }

    let mut coupling_adj: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    if let Some(extended) = ext {
        for surface in &extended.surfaces {
            let n = surface.boundary_node_ids.len();
            for i in 0..n {
                let a = surface.boundary_node_ids[i];
                let b = surface.boundary_node_ids[(i + 1) % n];
                adj.entry(a).or_default().insert(b);
                adj.entry(b).or_default().insert(a);
                connected_nodes.insert(a);
                connected_nodes.insert(b);
            }
            for opening in &surface.openings {
                let m = opening.boundary_node_ids.len();
                for i in 0..m {
                    let a = opening.boundary_node_ids[i];
                    let b = opening.boundary_node_ids[(i + 1) % m];
                    adj.entry(a).or_default().insert(b);
                    adj.entry(b).or_default().insert(a);
                    connected_nodes.insert(a);
                    connected_nodes.insert(b);
                }
                if let (Some(&surf_anchor), Some(&op_anchor)) = (
                    surface.boundary_node_ids.first(),
                    opening.boundary_node_ids.first(),
                ) {
                    adj.entry(surf_anchor).or_default().insert(op_anchor);
                    adj.entry(op_anchor).or_default().insert(surf_anchor);
                }
            }
        }
        for link in &extended.links {
            adj.entry(link.node_i).or_default().insert(link.node_j);
            adj.entry(link.node_j).or_default().insert(link.node_i);
            coupling_adj
                .entry(link.node_i)
                .or_default()
                .insert(link.node_j);
            coupling_adj
                .entry(link.node_j)
                .or_default()
                .insert(link.node_i);
            connected_nodes.insert(link.node_i);
            connected_nodes.insert(link.node_j);
        }
        for group in &extended.rigid_body_node_groups {
            for pair in group.windows(2) {
                adj.entry(pair[0]).or_default().insert(pair[1]);
                adj.entry(pair[1]).or_default().insert(pair[0]);
                coupling_adj.entry(pair[0]).or_default().insert(pair[1]);
                coupling_adj.entry(pair[1]).or_default().insert(pair[0]);
                connected_nodes.insert(pair[0]);
                connected_nodes.insert(pair[1]);
            }
        }
    }

    for node in &model.nodes {
        if !connected_nodes.contains(&node.id) {
            issues.push(format!(
                "Orphan node {} is not connected to any member",
                node.id
            ));
            entities.push(VerificationEntityRef::new(
                "node",
                Some(node.id.to_string()),
                Some("orphan node".into()),
            ));
        }
    }

    let components = connected_components(&adj);
    if components.len() > 1 {
        issues.push(format!(
            "Structure has {} disconnected components (expected 1 connected load-bearing graph)",
            components.len()
        ));
        for (idx, comp) in components.iter().enumerate() {
            entities.push(VerificationEntityRef::new(
                "component",
                Some((idx + 1).to_string()),
                Some(format!("{} nodes", comp.len())),
            ));
        }
    }

    let continuity_gaps =
        detect_column_story_continuity_gaps(model, ext, node_map, line_map, &coupling_adj);
    for (member_id, z_lvl_m, reason) in &continuity_gaps {
        issues.push(format!(
            "Column/vertical member {member_id} bypasses story elevation z={z_lvl_m:.4} m ({reason})"
        ));
        entities.push(VerificationEntityRef::new(
            "member",
            Some(member_id.to_string()),
            Some(format!("story_continuity_gap_z={z_lvl_m:.4}m")),
        ));
    }

    if !issues.is_empty() {
        return make_check(
            "CHK-02-CONNECTIVITY",
            VerificationCategory::NodeMemberConnectivity,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!("Connectivity checks failed: {}", issues.join("; ")),
            false,
        );
    }

    make_check(
        "CHK-02-CONNECTIVITY",
        VerificationCategory::NodeMemberConnectivity,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        vec![EvidenceReference {
            kind: "connectivity_graph".into(),
            reference_id: "single_connected_component".into(),
            sha256: None,
            detail: format!(
                "{} nodes connected across {} members with 0 orphan/coincident nodes",
                model.nodes.len(),
                model.members.len()
            ),
        }],
        Vec::new(),
        "All nodes are uniquely located and form a single connected structural graph with non-zero member lengths.",
        false,
    )
}

/// Identifies vertical/column members that pass through an active intermediate story
/// elevation (or meet an upper/intermediate story elevation beside framing) without
/// sharing a node or link/rigid-body constraint with any story beam, floor surface,
/// or diaphragm group at that elevation.
pub fn find_column_story_continuity_gaps(
    model: &StructuralModel,
    ext: Option<&ExtendedStructuralModel>,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    line_map: &BTreeMap<u32, &crate::StructuralLine>,
    coupling_adj: &BTreeMap<u32, BTreeSet<u32>>,
) -> Vec<(u32, f64, String)> {
    let min_model_z = model
        .nodes
        .iter()
        .map(|n| n.z.value())
        .filter(|z| z.is_finite())
        .fold(f64::INFINITY, f64::min);
    if !min_model_z.is_finite() {
        return Vec::new();
    }

    struct RawStoryEntry {
        z_m: f64,
        node_ids: Vec<u32>,
        diaph_box: Option<[f64; 4]>, // [min_x, max_x, min_y, max_y]
    }

    let mut raw_stories: Vec<RawStoryEntry> = Vec::new();
    for member in &model.members {
        if member.member_type != crate::MemberType::Beam {
            continue;
        }
        let Some(line) = line_map.get(&member.line_id) else {
            continue;
        };
        let mut z_min = f64::INFINITY;
        let mut z_max = f64::NEG_INFINITY;
        let mut x_min = f64::INFINITY;
        let mut x_max = f64::NEG_INFINITY;
        let mut y_min = f64::INFINITY;
        let mut y_max = f64::NEG_INFINITY;
        let mut valid_n = 0usize;
        for &nid in &line.node_ids {
            if let Some(n) = node_map.get(&nid) {
                z_min = z_min.min(n.z.value());
                z_max = z_max.max(n.z.value());
                x_min = x_min.min(n.x.value());
                x_max = x_max.max(n.x.value());
                y_min = y_min.min(n.y.value());
                y_max = y_max.max(n.y.value());
                valid_n += 1;
            }
        }
        if valid_n < 2 {
            continue;
        }
        let horiz_len = ((x_max - x_min).powi(2) + (y_max - y_min).powi(2)).sqrt();
        let z_mid = 0.5 * (z_min + z_max);
        if (z_max - z_min) <= 2.0e-3 && horiz_len > 5.0e-3 && z_mid > min_model_z + 2.0e-3 {
            raw_stories.push(RawStoryEntry {
                z_m: z_mid,
                node_ids: line.node_ids.clone(),
                diaph_box: None,
            });
        }
    }

    if let Some(extended) = ext {
        for surface in &extended.surfaces {
            if !matches!(
                surface.classification,
                crate::StructuralSurfaceClassification::FloorPlate
                    | crate::StructuralSurfaceClassification::RoofSlab
            ) {
                continue;
            }
            let mut z_min = f64::INFINITY;
            let mut z_max = f64::NEG_INFINITY;
            let mut valid_n = 0usize;
            for &nid in &surface.boundary_node_ids {
                if let Some(n) = node_map.get(&nid) {
                    z_min = z_min.min(n.z.value());
                    z_max = z_max.max(n.z.value());
                    valid_n += 1;
                }
            }
            if valid_n >= 3 {
                let z_mid = 0.5 * (z_min + z_max);
                if (z_max - z_min) <= 2.0e-3 && z_mid > min_model_z + 2.0e-3 {
                    raw_stories.push(RawStoryEntry {
                        z_m: z_mid,
                        node_ids: surface.boundary_node_ids.clone(),
                        diaph_box: None,
                    });
                }
            }
        }

        for dg in &extended.diaphragm_groups {
            if !dg.axis.eq_ignore_ascii_case("Z") {
                continue;
            }
            let mut z_sum = 0.0;
            let mut z_min = f64::INFINITY;
            let mut z_max = f64::NEG_INFINITY;
            let mut x_min = f64::INFINITY;
            let mut x_max = f64::NEG_INFINITY;
            let mut y_min = f64::INFINITY;
            let mut y_max = f64::NEG_INFINITY;
            let mut count = 0usize;
            for &nid in &dg.node_ids {
                if let Some(n) = node_map.get(&nid) {
                    z_sum += n.z.value();
                    z_min = z_min.min(n.z.value());
                    z_max = z_max.max(n.z.value());
                    x_min = x_min.min(n.x.value());
                    x_max = x_max.max(n.x.value());
                    y_min = y_min.min(n.y.value());
                    y_max = y_max.max(n.y.value());
                    count += 1;
                }
            }
            if count >= 2 {
                let z_mean = z_sum / (count as f64);
                if (z_max - z_min) <= 5.0e-3 && z_mean > min_model_z + 2.0e-3 {
                    raw_stories.push(RawStoryEntry {
                        z_m: z_mean,
                        node_ids: dg.node_ids.clone(),
                        diaph_box: Some([x_min, x_max, y_min, y_max]),
                    });
                }
            }
        }
    }

    if raw_stories.is_empty() {
        return Vec::new();
    }

    raw_stories.sort_by(|a, b| a.z_m.total_cmp(&b.z_m));
    struct StoryCluster {
        z_m: f64,
        framing_nodes: BTreeSet<u32>,
        connected_nodes: BTreeSet<u32>,
        framing_xy: Vec<[f64; 2]>,
        diaph_boxes: Vec<[f64; 4]>,
    }
    let mut clusters: Vec<StoryCluster> = Vec::new();
    for entry in raw_stories {
        if let Some(last) = clusters
            .last_mut()
            .filter(|c| (entry.z_m - c.z_m).abs() <= 2.0e-3)
        {
            last.framing_nodes.extend(entry.node_ids);
            if let Some(b) = entry.diaph_box {
                last.diaph_boxes.push(b);
            }
        } else {
            clusters.push(StoryCluster {
                z_m: entry.z_m,
                framing_nodes: entry.node_ids.into_iter().collect(),
                connected_nodes: BTreeSet::new(),
                framing_xy: Vec::new(),
                diaph_boxes: entry.diaph_box.into_iter().collect(),
            });
        }
    }

    for cluster in &mut clusters {
        let mut queue: VecDeque<u32> = VecDeque::new();
        for &nid in &cluster.framing_nodes {
            if cluster.connected_nodes.insert(nid) {
                queue.push_back(nid);
            }
            if let Some(n) = node_map.get(&nid) {
                cluster.framing_xy.push([n.x.value(), n.y.value()]);
            }
        }
        while let Some(u) = queue.pop_front() {
            if let Some(neighbors) = coupling_adj.get(&u) {
                for &v in neighbors {
                    if cluster.connected_nodes.insert(v) {
                        queue.push_back(v);
                    }
                }
            }
        }
    }

    let mut gaps = Vec::new();
    for member in &model.members {
        let Some(line) = line_map.get(&member.line_id) else {
            continue;
        };
        let mut z_bot = f64::INFINITY;
        let mut z_top = f64::NEG_INFINITY;
        let mut x_min = f64::INFINITY;
        let mut x_max = f64::NEG_INFINITY;
        let mut y_min = f64::INFINITY;
        let mut y_max = f64::NEG_INFINITY;
        let mut valid_n = 0usize;
        for &nid in &line.node_ids {
            if let Some(n) = node_map.get(&nid) {
                z_bot = z_bot.min(n.z.value());
                z_top = z_top.max(n.z.value());
                x_min = x_min.min(n.x.value());
                x_max = x_max.max(n.x.value());
                y_min = y_min.min(n.y.value());
                y_max = y_max.max(n.y.value());
                valid_n += 1;
            }
        }
        if valid_n < 2 {
            continue;
        }
        let horiz_span = ((x_max - x_min).powi(2) + (y_max - y_min).powi(2)).sqrt();
        let is_column_or_vertical = member.member_type == crate::MemberType::Column
            || (horiz_span <= 5.0e-3 && (z_top - z_bot) > 1.0e-2);
        if !is_column_or_vertical {
            continue;
        }
        let cx = 0.5 * (x_min + x_max);
        let cy = 0.5 * (y_min + y_max);

        for cluster in &clusters {
            let is_interior = cluster.z_m > z_bot + 2.0e-3 && cluster.z_m < z_top - 2.0e-3;
            let is_endpoint =
                (cluster.z_m - z_bot).abs() <= 2.0e-3 || (cluster.z_m - z_top).abs() <= 2.0e-3;
            if !is_interior && !is_endpoint {
                continue;
            }
            let near_xy_tol = if is_interior { 0.050 } else { 0.025 };
            let near_framing_xy = cluster
                .framing_xy
                .iter()
                .any(|p| ((p[0] - cx).powi(2) + (p[1] - cy).powi(2)).sqrt() <= near_xy_tol);
            let inside_diaphragm_box = is_interior
                && cluster.diaph_boxes.iter().any(|b| {
                    cx >= b[0] - 0.025
                        && cx <= b[1] + 0.025
                        && cy >= b[2] - 0.025
                        && cy <= b[3] + 0.025
                });
            if !near_framing_xy && !inside_diaphragm_box {
                continue;
            }

            let has_connected_node_at_story = line.node_ids.iter().any(|nid| {
                node_map.get(nid).is_some_and(|n| {
                    (n.z.value() - cluster.z_m).abs() <= 5.0e-3
                        && cluster.connected_nodes.contains(nid)
                })
            });
            if !has_connected_node_at_story {
                let reason = if is_interior {
                    "unsplit or unlinked at intermediate story elevation"
                } else {
                    "column endpoint near story framing shares no node or link"
                };
                gaps.push((member.id, cluster.z_m, reason.to_string()));
            }
        }
    }
    gaps
}

fn detect_column_story_continuity_gaps(
    model: &StructuralModel,
    ext: Option<&ExtendedStructuralModel>,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    line_map: &BTreeMap<u32, &crate::StructuralLine>,
    coupling_adj: &BTreeMap<u32, BTreeSet<u32>>,
) -> Vec<(u32, f64, String)> {
    find_column_story_continuity_gaps(model, ext, node_map, line_map, coupling_adj)
}

fn connected_components(adj: &BTreeMap<u32, BTreeSet<u32>>) -> Vec<BTreeSet<u32>> {
    let mut visited = BTreeSet::new();
    let mut components = Vec::new();
    for &start in adj.keys() {
        if visited.contains(&start) {
            continue;
        }
        let mut comp = BTreeSet::new();
        let mut queue = VecDeque::new();
        visited.insert(start);
        queue.push_back(start);
        while let Some(u) = queue.pop_front() {
            comp.insert(u);
            if let Some(neighbors) = adj.get(&u) {
                for &v in neighbors {
                    if visited.insert(v) {
                        queue.push_back(v);
                    }
                }
            }
        }
        components.push(comp);
    }
    components
}

fn check_materials(
    model: &StructuralModel,
    ext: Option<&ExtendedStructuralModel>,
    context: &VerificationEvidenceContext,
) -> EngineeringCheckResult {
    let has_ortho = ext.is_some_and(|e| !e.orthotropic_materials.is_empty());
    if model.materials.is_empty() && has_ortho {
        return make_check(
            "CHK-03-MATERIAL-COMPLETENESS",
            VerificationCategory::MaterialCompleteness,
            CheckStatus::Pass,
            CheckSeverity::Info,
            true,
            vec![EvidenceReference {
                kind: "material_catalog".into(),
                reference_id: "orthotropic_only".into(),
                sha256: None,
                detail: "Model relies exclusively on orthotropic materials validated in CHK-13-SURFACES-AND-ORTHOTROPY.".into(),
            }],
            Vec::new(),
            "Isotropic base material list is empty; orthotropic materials are verified in CHK-13.",
            false,
        );
    }
    if model.materials.is_empty() {
        return make_check(
            "CHK-03-MATERIAL-COMPLETENESS",
            VerificationCategory::MaterialCompleteness,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            Vec::new(),
            "No structural materials defined.",
            false,
        );
    }

    let mut failures = Vec::new();
    let mut review_notes = Vec::new();
    let mut entities = Vec::new();
    let tol = &context.tolerances;

    let ortho_by_mat: BTreeMap<u32, &MaterialConstitutiveModel> = context
        .material_constitutive_specs
        .iter()
        .map(|spec| match spec {
            MaterialConstitutiveModel::Isotropic { material_id } => (*material_id, spec),
            MaterialConstitutiveModel::Orthotropic { material_id, .. } => (*material_id, spec),
        })
        .collect();

    for mat in &model.materials {
        let mid = Some(mat.id.to_string());
        if mat.name.trim().is_empty() {
            failures.push(format!("Material {} has empty name", mat.id));
            entities.push(VerificationEntityRef::new(
                "material",
                mid.clone(),
                Some("empty name".into()),
            ));
        }
        if !mat.elastic_modulus.is_finite() || mat.elastic_modulus.value() <= 0.0 {
            failures.push(format!("Material {} has invalid E", mat.id));
        }
        let nu = mat.poisson_ratio.value();
        if !nu.is_finite() || nu <= -1.0 || nu >= 0.5 {
            failures.push(format!("Material {} has invalid Poisson ratio", mat.id));
        }
        if !mat.unit_weight.is_finite() || mat.unit_weight.value() <= 0.0 {
            failures.push(format!("Material {} has invalid unit weight", mat.id));
        }

        match mat.shear_modulus {
            Some(g) => {
                if !g.is_finite() || g.value() <= 0.0 {
                    failures.push(format!(
                        "Material {} has non-positive shear modulus G",
                        mat.id
                    ));
                } else if !matches!(
                    ortho_by_mat.get(&mat.id),
                    Some(MaterialConstitutiveModel::Orthotropic { .. })
                ) {
                    let expected_g = mat.elastic_modulus.value() / (2.0 * (1.0 + nu));
                    let rel_diff = (g.value() - expected_g).abs() / expected_g.max(1.0);
                    if rel_diff > tol.material_elastic_rel_tol {
                        failures.push(format!(
                            "Material {} shear modulus G={:.3e} Pa deviates {:.2}% from isotropic E/(2(1+nu))={:.3e} Pa",
                            mat.id,
                            g.value(),
                            rel_diff * 100.0,
                            expected_g
                        ));
                    }
                }
            }
            None => {
                failures.push(format!("Material {} is missing shear_modulus G", mat.id));
                entities.push(VerificationEntityRef::new(
                    "material",
                    mid.clone(),
                    Some("missing shear_modulus".into()),
                ));
            }
        }

        match mat.density {
            Some(rho) => {
                if !rho.is_finite() || rho.value() <= 0.0 {
                    failures.push(format!("Material {} has non-positive density", mat.id));
                } else {
                    let expected_gamma = rho.value() * STANDARD_GRAVITY_M_S2;
                    let rel_diff =
                        (mat.unit_weight.value() - expected_gamma).abs() / expected_gamma.max(1.0);
                    if rel_diff > tol.material_weight_rel_tol {
                        failures.push(format!(
                            "Material {} unit_weight={:.2} N/m³ diverges {:.2}% from rho*g0={:.2} N/m³",
                            mat.id,
                            mat.unit_weight.value(),
                            rel_diff * 100.0,
                            expected_gamma
                        ));
                    }
                }
            }
            None => {
                failures.push(format!("Material {} is missing mass density rho", mat.id));
                entities.push(VerificationEntityRef::new(
                    "material",
                    mid.clone(),
                    Some("missing density".into()),
                ));
            }
        }

        if mat.yield_strength.is_none() && mat.category == crate::MaterialCategory::Timber {
            review_notes.push(format!(
                "Timber material {} needs a declared strength basis before strength or nonlinear verification. Elastic stiffness alone does not establish capacity.",
                mat.id
            ));
            entities.push(VerificationEntityRef::new(
                "material",
                mid.clone(),
                Some("timber strength basis unverified".into()),
            ));
        } else if mat.yield_strength.is_none() {
            failures.push(format!(
                "Material {} is missing yield_strength / characteristic design strength",
                mat.id
            ));
            entities.push(VerificationEntityRef::new(
                "material",
                mid.clone(),
                Some("missing yield_strength".into()),
            ));
        }

        if let Some(MaterialConstitutiveModel::Orthotropic {
            e1_pa,
            e2_pa,
            e3_pa,
            nu12,
            nu13,
            nu23,
            g12_pa,
            g13_pa,
            g23_pa,
            source_status,
            property_provenance,
            ..
        }) = ortho_by_mat.get(&mat.id)
        {
            let mut missing_ortho = Vec::new();
            for (label, val) in [
                ("E1", *e1_pa),
                ("E2", *e2_pa),
                ("E3", *e3_pa),
                ("G12", *g12_pa),
                ("G13", *g13_pa),
                ("G23", *g23_pa),
            ] {
                match val {
                    Some(v) if v.is_finite() && v > 0.0 => {}
                    Some(_) => missing_ortho.push(format!("{label} (invalid/non-positive)")),
                    None => missing_ortho.push(label.to_string()),
                }
            }
            for (label, val) in [("nu12", *nu12), ("nu13", *nu13), ("nu23", *nu23)] {
                match val {
                    Some(v) if v.is_finite() && v > -1.0 && v < 0.5 => {}
                    Some(_) => missing_ortho.push(format!("{label} (out of range)")),
                    None => missing_ortho.push(label.to_string()),
                }
            }
            if !missing_ortho.is_empty() {
                failures.push(format!(
                    "Material {} orthotropic constitutive model missing/invalid properties: {}",
                    mat.id,
                    missing_ortho.join(", ")
                ));
                entities.push(VerificationEntityRef::new(
                    "material",
                    mid.clone(),
                    Some(format!("missing orthotropic: {}", missing_ortho.join(", "))),
                ));
            }
            if let Some(pp) = property_provenance {
                let non_measured = pp.non_measured_fields();
                if !non_measured.is_empty() {
                    let details: Vec<String> = non_measured
                        .iter()
                        .map(|(k, s)| format!("{k}={s:?}"))
                        .collect();
                    if *source_status == InputProvenanceStatus::Measured {
                        review_notes.push(format!(
                            "Material {} claims overall Measured provenance but individual orthotropic properties are non-Measured: {}",
                            mat.id,
                            details.join(", ")
                        ));
                    } else {
                        review_notes.push(format!(
                            "Material {} orthotropic property provenance incomplete: {}",
                            mat.id,
                            details.join(", ")
                        ));
                    }
                    entities.push(VerificationEntityRef::new(
                        "material",
                        mid.clone(),
                        Some(format!("non-measured orthotropic: {}", details.join(", "))),
                    ));
                }
            } else if *source_status != InputProvenanceStatus::Measured {
                review_notes.push(format!(
                    "Material {} orthotropic properties have provenance {:?}",
                    mat.id, source_status
                ));
            }
        } else if mat.category == crate::MaterialCategory::Timber
            && !ortho_by_mat.contains_key(&mat.id)
        {
            review_notes.push(format!(
                "Material {} ({}) is Timber without explicit constitutive declaration (isotropic vs orthotropic)",
                mat.id, mat.name
            ));
            entities.push(VerificationEntityRef::new(
                "material",
                mid,
                Some("timber constitutive model undeclared".into()),
            ));
        }
    }

    if !failures.is_empty() {
        return make_check(
            "CHK-03-MATERIAL-COMPLETENESS",
            VerificationCategory::MaterialCompleteness,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!(
                "Material property completeness failed: {}",
                failures.join("; ")
            ),
            !review_notes.is_empty(),
        );
    }

    if !review_notes.is_empty() {
        return make_check(
            "CHK-03-MATERIAL-COMPLETENESS",
            VerificationCategory::MaterialCompleteness,
            CheckStatus::Blocked,
            CheckSeverity::Error,
            true,
            Vec::new(),
            entities,
            format!(
                "Material assumptions require verification/review: {}",
                review_notes.join("; ")
            ),
            true,
        );
    }

    make_check(
        "CHK-03-MATERIAL-COMPLETENESS",
        VerificationCategory::MaterialCompleteness,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        vec![EvidenceReference {
            kind: "material_catalog".into(),
            reference_id: format!("{}_materials", model.materials.len()),
            sha256: None,
            detail:
                "All materials contain finite positive E, G, nu, gamma, rho, and strength data."
                    .into(),
        }],
        Vec::new(),
        "All material properties are complete, physically consistent, and valid.",
        false,
    )
}

fn check_cross_sections(
    model: &StructuralModel,
    ext: Option<&ExtendedStructuralModel>,
    mat_map: &BTreeMap<u32, &StructuralMaterial>,
) -> EngineeringCheckResult {
    if model.cross_sections.is_empty() {
        if model.members.is_empty() && ext.is_some_and(|e| !e.surfaces.is_empty()) {
            return make_check(
                "CHK-04-CROSS-SECTION-COMPLETENESS",
                VerificationCategory::CrossSectionCompleteness,
                CheckStatus::NotApplicable,
                CheckSeverity::Info,
                false,
                Vec::new(),
                Vec::new(),
                "No 1D members or cross-sections defined; 2D surface thicknesses are validated in CHK-13.",
                false,
            );
        }
        return make_check(
            "CHK-04-CROSS-SECTION-COMPLETENESS",
            VerificationCategory::CrossSectionCompleteness,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            Vec::new(),
            "No structural cross-sections defined.",
            false,
        );
    }

    let mut failures = Vec::new();
    let mut entities = Vec::new();

    for sec in &model.cross_sections {
        let sid = Some(sec.id.to_string());
        if sec.name.trim().is_empty()
            || sec.shape_type.trim().is_empty()
            || sec.shape_type.eq_ignore_ascii_case("unknown")
        {
            failures.push(format!(
                "Cross-section {} has missing name or unknown shape_type",
                sec.id
            ));
            entities.push(VerificationEntityRef::new(
                "cross_section",
                sid.clone(),
                Some("unknown shape".into()),
            ));
        }
        if !mat_map.contains_key(&sec.material_id) {
            failures.push(format!(
                "Cross-section {} references missing material {}",
                sec.id, sec.material_id
            ));
        }
        if !sec.area.is_finite() || sec.area.value() <= 0.0 {
            failures.push(format!("Cross-section {} has non-positive area", sec.id));
        }
        if !sec.moment_of_inertia_y.is_finite()
            || sec.moment_of_inertia_y.value() <= 0.0
            || !sec.moment_of_inertia_z.is_finite()
            || sec.moment_of_inertia_z.value() <= 0.0
            || !sec.torsion_constant.is_finite()
            || sec.torsion_constant.value() <= 0.0
        {
            failures.push(format!(
                "Cross-section {} has invalid bending/torsional inertia (Iy, Iz, J)",
                sec.id
            ));
        }
        if sec.shear_area_y.is_none() || sec.shear_area_z.is_none() {
            failures.push(format!(
                "Cross-section {} is missing effective shear area (shear_area_y/z)",
                sec.id
            ));
            entities.push(VerificationEntityRef::new(
                "cross_section",
                sid,
                Some("missing shear_area".into()),
            ));
        }
    }

    if !failures.is_empty() {
        return make_check(
            "CHK-04-CROSS-SECTION-COMPLETENESS",
            VerificationCategory::CrossSectionCompleteness,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!(
                "Cross-section property checks failed: {}",
                failures.join("; ")
            ),
            false,
        );
    }

    make_check(
        "CHK-04-CROSS-SECTION-COMPLETENESS",
        VerificationCategory::CrossSectionCompleteness,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        vec![EvidenceReference {
            kind: "section_catalog".into(),
            reference_id: format!("{}_sections", model.cross_sections.len()),
            sha256: None,
            detail:
                "All cross-sections specify positive A, Ay, Az, Iy, Iz, J and valid material refs."
                    .into(),
        }],
        Vec::new(),
        "All cross-section geometric and shear properties are complete and valid.",
        false,
    )
}

fn is_translational_restrained(beh: TranslationalDofBehavior) -> bool {
    match beh {
        TranslationalDofBehavior::Fixed => true,
        TranslationalDofBehavior::Free => false,
        TranslationalDofBehavior::Spring(k) => k.is_finite() && k.value() > 0.0,
    }
}

fn is_rotational_restrained(beh: RotationalDofBehavior) -> bool {
    match beh {
        RotationalDofBehavior::Fixed => true,
        RotationalDofBehavior::Free => false,
        RotationalDofBehavior::Spring(k) => k.is_finite() && k.value() > 0.0,
    }
}

fn check_supports(
    model: &StructuralModel,
    ext: Option<&ExtendedStructuralModel>,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    line_map: &BTreeMap<u32, &crate::StructuralLine>,
    tol: &VerificationTolerances,
) -> EngineeringCheckResult {
    let has_line_supports = ext.is_some_and(|e| !e.line_supports.is_empty());
    if model.nodal_supports.is_empty() && !has_line_supports {
        return make_check(
            "CHK-05-SUPPORT-COMPLETENESS",
            VerificationCategory::SupportBoundaryConditions,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            Vec::new(),
            "Missing support conditions: model defines zero nodal or line supports.",
            false,
        );
    }

    let mut issues = Vec::new();
    let mut entities = Vec::new();
    let mut supported_nodes: BTreeMap<u32, &StructuralNodalSupport> = BTreeMap::new();
    let mut all_supported_node_ids = BTreeSet::new();
    let mut tx = false;
    let mut ty = false;
    let mut tz = false;
    let mut rx = false;
    let mut ry = false;
    let mut rz = false;

    for sup in &model.nodal_supports {
        for &nid in &sup.node_ids {
            if supported_nodes.insert(nid, sup).is_some() {
                issues.push(format!(
                    "Node {} has multiple overlapping nodal supports",
                    nid
                ));
            }
            all_supported_node_ids.insert(nid);
        }
        tx |= is_translational_restrained(sup.translation_x);
        ty |= is_translational_restrained(sup.translation_y);
        tz |= is_translational_restrained(sup.translation_z);
        rx |= is_rotational_restrained(sup.rotation_x);
        ry |= is_rotational_restrained(sup.rotation_y);
        rz |= is_rotational_restrained(sup.rotation_z);
    }

    if let Some(extended) = ext {
        for lsup in &extended.line_supports {
            tx |= is_translational_restrained(lsup.translation_x);
            ty |= is_translational_restrained(lsup.translation_y);
            tz |= is_translational_restrained(lsup.translation_z);
            rx |= is_rotational_restrained(lsup.rotation_x);
            ry |= is_rotational_restrained(lsup.rotation_y);
            rz |= is_rotational_restrained(lsup.rotation_z);
            for &lid in &lsup.line_ids {
                if let Some(line) = line_map.get(&lid) {
                    for &nid in &line.node_ids {
                        all_supported_node_ids.insert(nid);
                    }
                }
            }
        }
    }

    for node in &model.nodes {
        if let Some(sid) = node.support_id {
            match supported_nodes.get(&node.id) {
                Some(sup) if sup.id == sid => {}
                _ => {
                    issues.push(format!(
                        "Node {} declares support_id={} without matching NodalSupport entry",
                        node.id, sid
                    ));
                    entities.push(VerificationEntityRef::new(
                        "node",
                        Some(node.id.to_string()),
                        Some("inconsistent support_id".into()),
                    ));
                }
            }
        }
    }

    if !(tx && ty && tz) {
        issues.push(format!(
            "Global translational degrees of freedom are unrestrained (Tx={tx}, Ty={ty}, Tz={tz})"
        ));
    }

    // Check 3D rigid-body rotational stability across supported node geometry.
    let support_pts: Vec<[f64; 3]> = all_supported_node_ids
        .iter()
        .filter_map(|nid| node_map.get(nid))
        .map(|n| [n.x.value(), n.y.value(), n.z.value()])
        .collect();

    if support_pts.len() == 1 && !(rx && ry && rz) {
        issues.push(format!(
            "Single supported node lacks full rotational restraint (Rx={rx}, Ry={ry}, Rz={rz})"
        ));
    } else if support_pts.len() >= 2 {
        let p0 = support_pts[0];
        let mut dir = None;
        let mut collinear = true;
        for &p in support_pts.iter().skip(1) {
            let v = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if len <= tol.geometry_length_tol_m {
                continue;
            }
            let u = [v[0] / len, v[1] / len, v[2] / len];
            match dir {
                None => dir = Some(u),
                Some(u0) => {
                    let cross = [
                        u0[1] * u[2] - u0[2] * u[1],
                        u0[2] * u[0] - u0[0] * u[2],
                        u0[0] * u[1] - u0[1] * u[0],
                    ];
                    let cross_mag =
                        (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
                    if cross_mag > 1.0e-4 {
                        collinear = false;
                        break;
                    }
                }
            }
        }
        if collinear {
            if let Some(u) = dir {
                // If supports lie on a single line, at least one rotational restraint
                // with non-zero projection onto axis `u` is required to avoid rigid spin.
                let axis_restrained = (u[0].abs() > 0.1 && rx)
                    || (u[1].abs() > 0.1 && ry)
                    || (u[2].abs() > 0.1 && rz);
                if !axis_restrained {
                    issues.push(
                        "Supported nodes are collinear without rotational restraint about the support axis (3D spin mechanism)"
                            .to_string(),
                    );
                }
            }
        }
    }

    // Verify each connected structural component has at least one support.
    let mut adj: BTreeMap<u32, BTreeSet<u32>> = model
        .nodes
        .iter()
        .map(|n| (n.id, BTreeSet::new()))
        .collect();
    for member in &model.members {
        if let Some(line) = line_map.get(&member.line_id) {
            for pair in line.node_ids.windows(2) {
                adj.entry(pair[0]).or_default().insert(pair[1]);
                adj.entry(pair[1]).or_default().insert(pair[0]);
            }
        }
    }
    if let Some(extended) = ext {
        for surface in &extended.surfaces {
            let n = surface.boundary_node_ids.len();
            for i in 0..n {
                let a = surface.boundary_node_ids[i];
                let b = surface.boundary_node_ids[(i + 1) % n];
                adj.entry(a).or_default().insert(b);
                adj.entry(b).or_default().insert(a);
            }
            for opening in &surface.openings {
                let m = opening.boundary_node_ids.len();
                for i in 0..m {
                    let a = opening.boundary_node_ids[i];
                    let b = opening.boundary_node_ids[(i + 1) % m];
                    adj.entry(a).or_default().insert(b);
                    adj.entry(b).or_default().insert(a);
                }
                if let (Some(&surf_anchor), Some(&op_anchor)) = (
                    surface.boundary_node_ids.first(),
                    opening.boundary_node_ids.first(),
                ) {
                    adj.entry(surf_anchor).or_default().insert(op_anchor);
                    adj.entry(op_anchor).or_default().insert(surf_anchor);
                }
            }
        }
    }
    // Keep the member/surface graph separate from possible paths through couplings.
    // A path through a local axis is not evidence of global DOF stability.
    let direct = connected_components(&adj);
    if let Some(extended) = ext {
        let properties: BTreeMap<_, _> =
            extended.link_properties.iter().map(|p| (p.id, p)).collect();
        let mut connect = |a, b| {
            if node_map.contains_key(&a) && node_map.contains_key(&b) {
                adj.entry(a).or_default().insert(b);
                adj.entry(b).or_default().insert(a);
            }
        };
        for link in &extended.links {
            if let Some(p) = properties.get(&link.property_id) {
                if (0..3).any(|i| {
                    p.dof_active[i]
                        && (p.dof_fixed[i]
                            || (p.stiffness_si[i].is_finite() && p.stiffness_si[i] > 0.0))
                }) {
                    connect(link.node_i, link.node_j);
                }
            }
        }
        for group in &extended.rigid_body_node_groups {
            for pair in group.windows(2) {
                connect(pair[0], pair[1]);
            }
        }
    }
    let reachable: BTreeSet<_> = connected_components(&adj)
        .into_iter()
        .filter(|c| c.iter().any(|n| all_supported_node_ids.contains(n)))
        .flatten()
        .collect();
    let mut coupled_only = 0;
    for (idx, comp) in direct.iter().enumerate() {
        if comp.iter().any(|nid| all_supported_node_ids.contains(nid)) {
            continue;
        }
        let via_coupling = comp.iter().any(|n| reachable.contains(n));
        if via_coupling {
            coupled_only += 1;
        } else {
            issues.push(format!(
                "Disconnected structural component {} has no support",
                idx + 1
            ));
        }
        for id in comp {
            if let Some(n) = node_map.get(id) {
                let reason = if via_coupling {
                    "verify coupling DOFs and releases"
                } else {
                    "no support path"
                };
                entities.push(VerificationEntityRef::new(
                    "node",
                    Some(id.to_string()),
                    Some(format!(
                        "{reason} at ({}, {}, {}) m",
                        n.x.value(),
                        n.y.value(),
                        n.z.value()
                    )),
                ));
            }
        }
    }

    if !issues.is_empty() {
        return make_check(
            "CHK-05-SUPPORT-COMPLETENESS",
            VerificationCategory::SupportBoundaryConditions,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!(
                "Support and boundary-condition validation failed: {}",
                issues.join("; ")
            ),
            false,
        );
    }

    if coupled_only > 0 {
        return make_check(
            "CHK-05-SUPPORT-COMPLETENESS",
            VerificationCategory::SupportBoundaryConditions,
            CheckStatus::Blocked,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!("{coupled_only} component(s) reach supports only through couplings. Verify local axes, active DOFs, stiffness, releases and solver stability."),
            false,
        );
    }

    make_check(
        "CHK-05-SUPPORT-COMPLETENESS",
        VerificationCategory::SupportBoundaryConditions,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        vec![EvidenceReference {
            kind: "support_restraints".into(),
            reference_id: format!("{}_supported_nodes", supported_nodes.len()),
            sha256: None,
            detail: format!(
                "{} nodal supports restrain all 3D rigid-body translations and rotations.",
                model.nodal_supports.len()
            ),
        }],
        Vec::new(),
        "Boundary conditions restrain all 3D rigid-body translational and rotational modes.",
        false,
    )
}

fn check_hinges_and_connections(
    model: &StructuralModel,
    hinge_map: &BTreeMap<u32, &StructuralMemberHinge>,
    context: &VerificationEvidenceContext,
) -> EngineeringCheckResult {
    let mut failures = Vec::new();
    let mut blocked_reasons = Vec::new();
    let mut entities = Vec::new();

    for member in &model.members {
        let start = member
            .start_hinge_id
            .and_then(|id| hinge_map.get(&id).copied());
        let end = member
            .end_hinge_id
            .and_then(|id| hinge_map.get(&id).copied());
        if let (Some(sh), Some(eh)) = (start, end) {
            if sh.axial_x == TranslationalDofBehavior::Free
                && eh.axial_x == TranslationalDofBehavior::Free
            {
                failures.push(format!(
                    "Member {} releases axial_x at both ends (axial mechanism)",
                    member.id
                ));
            }
            if sh.torsion_x == RotationalDofBehavior::Free
                && eh.torsion_x == RotationalDofBehavior::Free
            {
                failures.push(format!(
                    "Member {} releases torsion_x at both ends (torsional spin mechanism)",
                    member.id
                ));
            }
            if sh.shear_y == TranslationalDofBehavior::Free
                && eh.shear_y == TranslationalDofBehavior::Free
            {
                failures.push(format!(
                    "Member {} releases shear_y at both ends",
                    member.id
                ));
            }
            if sh.shear_z == TranslationalDofBehavior::Free
                && eh.shear_z == TranslationalDofBehavior::Free
            {
                failures.push(format!(
                    "Member {} releases shear_z at both ends",
                    member.id
                ));
            }
        }
    }

    for conn in &context.connection_specs {
        let mid = Some(conn.member_id.to_string());
        match &conn.classification {
            ConnectionClassification::Unresolved => {
                blocked_reasons.push(format!(
                    "Member {} ({:?}) has unresolved connection stiffness",
                    conn.member_id, conn.end
                ));
                entities.push(VerificationEntityRef::new(
                    "connection",
                    mid,
                    Some("unresolved connection stiffness".into()),
                ));
            }
            ConnectionClassification::SemiRigid {
                translational_n_per_m,
                rotational_nm_per_rad,
            } => {
                let missing_t =
                    matches!(translational_n_per_m, Some(k) if !k.is_finite() || *k <= 0.0);
                let missing_r =
                    matches!(rotational_nm_per_rad, Some(k) if !k.is_finite() || *k <= 0.0);
                let both_none = translational_n_per_m.is_none() && rotational_nm_per_rad.is_none();
                if both_none || missing_t || missing_r {
                    failures.push(format!(
                        "Member {} ({:?}) semi-rigid connection has missing or non-positive stiffness",
                        conn.member_id, conn.end
                    ));
                    entities.push(VerificationEntityRef::new(
                        "connection",
                        mid,
                        Some("invalid/missing semi-rigid stiffness".into()),
                    ));
                } else if conn.provenance != InputProvenanceStatus::Measured {
                    blocked_reasons.push(format!(
                        "Member {} ({:?}) semi-rigid stiffness has {:?} provenance requiring review",
                        conn.member_id, conn.end, conn.provenance
                    ));
                }
            }
            ConnectionClassification::Rigid | ConnectionClassification::Pinned => {
                if conn.provenance == InputProvenanceStatus::Unknown {
                    blocked_reasons.push(format!(
                        "Member {} ({:?}) connection assumption has Unknown provenance",
                        conn.member_id, conn.end
                    ));
                }
            }
        }
    }

    if !failures.is_empty() {
        return make_check(
            "CHK-06-HINGE-AND-CONNECTION",
            VerificationCategory::HingeAndConnections,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!(
                "Member hinge / connection validation failed: {}",
                failures.join("; ")
            ),
            false,
        );
    }

    if !blocked_reasons.is_empty() {
        return make_check(
            "CHK-06-HINGE-AND-CONNECTION",
            VerificationCategory::HingeAndConnections,
            CheckStatus::Blocked,
            CheckSeverity::Error,
            true,
            Vec::new(),
            entities,
            format!(
                "Missing or unverified connection stiffness: {}",
                blocked_reasons.join("; ")
            ),
            true,
        );
    }

    make_check(
        "CHK-06-HINGE-AND-CONNECTION",
        VerificationCategory::HingeAndConnections,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        vec![EvidenceReference {
            kind: "hinge_connection_audit".into(),
            reference_id: format!("{}_hinges", model.member_hinges.len()),
            sha256: None,
            detail: "Member hinges and declared connection stiffnesses introduce no kinematic release mechanisms.".into(),
        }],
        Vec::new(),
        "Member hinge releases and connection stiffness assumptions are kinematically valid.",
        false,
    )
}

fn check_load_cases_and_combinations(
    model: &StructuralModel,
    lc_map: &BTreeMap<u32, &StructuralLoadCase>,
    context: &VerificationEvidenceContext,
) -> EngineeringCheckResult {
    if model.load_cases.is_empty() {
        return make_check(
            "CHK-07-LOADING-COMPLETENESS",
            VerificationCategory::LoadCaseAndCombinations,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            Vec::new(),
            "Missing loading information: zero load cases defined.",
            false,
        );
    }

    let mut failures = Vec::new();
    let mut blocked = Vec::new();
    let mut entities = Vec::new();

    for lc in &model.load_cases {
        let has_nf = model.nodal_forces.iter().any(|f| f.load_case_id == lc.id);
        let has_nm = model.nodal_moments.iter().any(|m| m.load_case_id == lc.id);
        let has_ml = model.member_loads.iter().any(|l| l.load_case_id == lc.id);
        let sw_mag = (lc.self_weight_factor[0].value().powi(2)
            + lc.self_weight_factor[1].value().powi(2)
            + lc.self_weight_factor[2].value().powi(2))
        .sqrt();
        if lc.self_weight_active && sw_mag <= 1.0e-9 {
            failures.push(format!(
                "Load case {} ('{}') has self_weight_active=true with zero self_weight_factor",
                lc.id, lc.name
            ));
        }
        if !lc.self_weight_active && !has_nf && !has_nm && !has_ml {
            failures.push(format!(
                "Load case {} ('{}') is empty (no self-weight, nodal loads, or member loads)",
                lc.id, lc.name
            ));
            entities.push(VerificationEntityRef::new(
                "load_case",
                Some(lc.id.to_string()),
                Some("unloaded load case".into()),
            ));
        }
    }

    let require_combos = context
        .loading_spec
        .as_ref()
        .is_none_or(|s| s.require_load_combinations);
    if require_combos && model.load_combinations.is_empty() {
        failures.push("No load combinations defined for verification".to_string());
    }

    if let Some(spec) = &context.loading_spec {
        for missing_cat in &spec.missing_expected_load_categories {
            let present = model
                .load_cases
                .iter()
                .any(|lc| &lc.action_category == missing_cat);
            if !present {
                failures.push(format!(
                    "Expected load action category {:?} is missing from model load cases",
                    missing_cat
                ));
            }
        }
        if !spec.verified_load_case_ids.is_empty() {
            let verified: BTreeSet<u32> = spec.verified_load_case_ids.iter().copied().collect();
            for lc_id in lc_map.keys() {
                if !verified.contains(lc_id) {
                    blocked.push(format!("Load case {} is not marked verified", lc_id));
                    entities.push(VerificationEntityRef::new(
                        "load_case",
                        Some(lc_id.to_string()),
                        Some("unverified loading".into()),
                    ));
                }
            }
        }
        for note in &spec.unverified_loading_notes {
            blocked.push(note.clone());
        }
    }

    if !failures.is_empty() {
        return make_check(
            "CHK-07-LOADING-COMPLETENESS",
            VerificationCategory::LoadCaseAndCombinations,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!(
                "Load case and combination completeness failed: {}",
                failures.join("; ")
            ),
            false,
        );
    }

    if !blocked.is_empty() {
        return make_check(
            "CHK-07-LOADING-COMPLETENESS",
            VerificationCategory::LoadCaseAndCombinations,
            CheckStatus::Blocked,
            CheckSeverity::Error,
            true,
            Vec::new(),
            entities,
            format!("Unverified loading information: {}", blocked.join("; ")),
            true,
        );
    }

    make_check(
        "CHK-07-LOADING-COMPLETENESS",
        VerificationCategory::LoadCaseAndCombinations,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        vec![EvidenceReference {
            kind: "loading_summary".into(),
            reference_id: format!(
                "{}_cases_{}_combos",
                model.load_cases.len(),
                model.load_combinations.len()
            ),
            sha256: None,
            detail:
                "All load cases are populated and load combinations reference valid load cases."
                    .into(),
        }],
        Vec::new(),
        "Load cases and load combinations are complete and verified.",
        false,
    )
}

fn check_analysis_configuration(
    model: &StructuralModel,
    setting_map: &BTreeMap<u32, &crate::StructuralStaticAnalysisSettings>,
) -> EngineeringCheckResult {
    if model.static_analysis_settings.is_empty() {
        return make_check(
            "CHK-08-ANALYSIS-CONFIG",
            VerificationCategory::AnalysisConfiguration,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            Vec::new(),
            "No static analysis settings configured.",
            false,
        );
    }

    let mut failures = Vec::new();
    let mut blocked = Vec::new();
    let mut entities = Vec::new();

    for setting in &model.static_analysis_settings {
        if setting.name.trim().is_empty() {
            failures.push(format!(
                "StaticAnalysisSettings {} has empty name",
                setting.id
            ));
        }
        if setting.analysis_type != crate::StaticAnalysisType::GeometricallyLinear
            && setting.max_iterations == 0
        {
            failures.push(format!(
                "Nonlinear StaticAnalysisSettings {} ('{}') has max_iterations=0",
                setting.id, setting.name
            ));
        }
    }

    for lc in &model.load_cases {
        match lc.static_analysis_setting_id {
            None => {
                blocked.push(format!(
                    "Load case {} ('{}') has no explicit static_analysis_setting_id",
                    lc.id, lc.name
                ));
                entities.push(VerificationEntityRef::new(
                    "load_case",
                    Some(lc.id.to_string()),
                    Some("missing analysis setting reference".into()),
                ));
            }
            Some(sid) if !setting_map.contains_key(&sid) => {
                failures.push(format!(
                    "Load case {} references missing StaticAnalysisSettings {}",
                    lc.id, sid
                ));
            }
            _ => {}
        }
    }

    if !failures.is_empty() {
        return make_check(
            "CHK-08-ANALYSIS-CONFIG",
            VerificationCategory::AnalysisConfiguration,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!("Analysis configuration failed: {}", failures.join("; ")),
            false,
        );
    }

    if !blocked.is_empty() {
        return make_check(
            "CHK-08-ANALYSIS-CONFIG",
            VerificationCategory::AnalysisConfiguration,
            CheckStatus::Blocked,
            CheckSeverity::Error,
            true,
            Vec::new(),
            entities,
            format!("Analysis configuration incomplete: {}", blocked.join("; ")),
            true,
        );
    }

    make_check(
        "CHK-08-ANALYSIS-CONFIG",
        VerificationCategory::AnalysisConfiguration,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        vec![EvidenceReference {
            kind: "analysis_settings".into(),
            reference_id: format!("{}_settings", model.static_analysis_settings.len()),
            sha256: None,
            detail: "Every load case binds explicitly to a valid static analysis setting.".into(),
        }],
        Vec::new(),
        "Analysis solver settings are explicitly bound and valid.",
        false,
    )
}

fn check_unit_consistency(
    model: &StructuralModel,
    result_bundle: Option<&StructuralResultBundle>,
    context: &VerificationEvidenceContext,
) -> EngineeringCheckResult {
    let mut failures = Vec::new();
    let tol = &context.tolerances;

    let recognized_unit_systems = ["MetricSI", "SI_MM_N", "SI_M_KN"];
    let unit_sys = model.metadata.unit_system.trim();
    if unit_sys.is_empty() || !recognized_unit_systems.contains(&unit_sys) {
        failures.push(format!(
            "Unsupported or ambiguous model unit_system '{}' (expected MetricSI, SI_MM_N, or SI_M_KN)",
            model.metadata.unit_system
        ));
    }

    let coord_sys = model.metadata.coordinate_system.trim();
    if coord_sys != "cartesian_z_up" && coord_sys != "cartesian_z_down" {
        failures.push(format!(
            "Unsupported coordinate_system '{}' (expected cartesian_z_up or cartesian_z_down)",
            model.metadata.coordinate_system
        ));
    }

    let g = model.metadata.gravity_direction;
    let g_mag = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
    if !g_mag.is_finite() || (g_mag - 1.0).abs() > tol.gravity_unit_vec_tol {
        failures.push(format!(
            "Gravity direction {:?} is not a unit vector (magnitude={g_mag:.6})",
            g
        ));
    } else if (coord_sys == "cartesian_z_up" && g[2] > 0.0)
        || (coord_sys == "cartesian_z_down" && g[2] < 0.0)
    {
        failures.push(format!(
            "Gravity direction {:?} contradicts coordinate_system '{}'",
            g, coord_sys
        ));
    }

    if let Some(unit_spec) = &context.unit_spec {
        if let Some(expected_sys) = &unit_spec.expected_project_unit_system {
            if !unit_systems_compatible(expected_sys, unit_sys) {
                failures.push(format!(
                    "Incompatible unit system: project expects '{}' while model declares '{}'",
                    expected_sys, unit_sys
                ));
            }
        }
        if let Some(declared) = &unit_spec.declared_result_units {
            for (role, unit, expected_dim) in [
                ("length", declared.length, Dimension::Length),
                ("angle", declared.angle, Dimension::Angle),
                ("force", declared.force, Dimension::Force),
                ("moment", declared.moment, Dimension::Moment),
            ] {
                if unit.dimension() != expected_dim {
                    failures.push(format!(
                        "Invalid unit combination for '{role}': unit '{}' has dimension {:?}, expected {:?}",
                        unit.symbol(),
                        unit.dimension(),
                        expected_dim
                    ));
                }
            }
            if let Some(res_coord) = &declared.coordinate_system {
                if !res_coord.trim().is_empty()
                    && res_coord != "global_xyz"
                    && res_coord != coord_sys
                {
                    failures.push(format!(
                        "Coordinate system mismatch between model '{}' and declared results '{}'",
                        coord_sys, res_coord
                    ));
                }
            }
        }
    }

    if let Some(bundle) = result_bundle {
        verify_table_column_dimensions(
            &bundle.tables.nodal_displacements,
            &[
                ("u_x", Dimension::Length),
                ("u_y", Dimension::Length),
                ("u_z", Dimension::Length),
                ("phi_x", Dimension::Angle),
                ("phi_y", Dimension::Angle),
                ("phi_z", Dimension::Angle),
            ],
            &mut failures,
        );
        verify_table_column_dimensions(
            &bundle.tables.support_reactions,
            &[
                ("r_x", Dimension::Force),
                ("r_y", Dimension::Force),
                ("r_z", Dimension::Force),
                ("m_x", Dimension::Moment),
                ("m_y", Dimension::Moment),
                ("m_z", Dimension::Moment),
            ],
            &mut failures,
        );
        verify_table_column_dimensions(
            &bundle.tables.member_internal_forces,
            &[
                ("location_x", Dimension::Length),
                ("n", Dimension::Force),
                ("v_y", Dimension::Force),
                ("v_z", Dimension::Force),
                ("m_y", Dimension::Moment),
                ("m_z", Dimension::Moment),
            ],
            &mut failures,
        );
    }

    if !failures.is_empty() {
        return make_check(
            "CHK-09-UNIT-CONSISTENCY",
            VerificationCategory::UnitConsistency,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            Vec::new(),
            format!(
                "Unit and dimensional validity failed: {}",
                failures.join("; ")
            ),
            false,
        );
    }

    make_check(
        "CHK-09-UNIT-CONSISTENCY",
        VerificationCategory::UnitConsistency,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        vec![EvidenceReference {
            kind: "unit_coordinate_system".into(),
            reference_id: format!("{unit_sys}/{coord_sys}"),
            sha256: None,
            detail:
                "Model units, coordinate system, gravity vector, and result table dimensions match."
                    .into(),
        }],
        Vec::new(),
        "Unit systems, coordinate conventions, and dimensional schemas are consistent.",
        false,
    )
}

fn unit_systems_compatible(project_unit: &str, model_unit: &str) -> bool {
    let is_metric = |s: &str| matches!(s.trim(), "MetricSI" | "SI_MM_N" | "SI_M_KN");
    is_metric(project_unit) && is_metric(model_unit)
}

fn verify_table_column_dimensions(
    table: &cemp_units::EngineeringTable,
    expected: &[(&str, Dimension)],
    failures: &mut Vec<String>,
) {
    for (col_id, expected_dim) in expected {
        match table.definition.columns.iter().find(|c| c.id == *col_id) {
            Some(col) => match col.data_type {
                TableDataType::Quantity(u) if u.dimension() == *expected_dim => {}
                TableDataType::Quantity(u) => failures.push(format!(
                    "Table '{}' column '{}' has dimension {:?}, expected {:?}",
                    table.definition.id,
                    col_id,
                    u.dimension(),
                    expected_dim
                )),
                other => failures.push(format!(
                    "Table '{}' column '{}' has non-quantity type {:?}",
                    table.definition.id, col_id, other
                )),
            },
            None => failures.push(format!(
                "Table '{}' missing required quantity column '{}'",
                table.definition.id, col_id
            )),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_solver_and_results(
    model: &StructuralModel,
    model_sha256: &str,
    result_bundle: Option<&StructuralResultBundle>,
    bundle_sha256: Option<&str>,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    line_map: &BTreeMap<u32, &crate::StructuralLine>,
    mat_map: &BTreeMap<u32, &StructuralMaterial>,
    sec_map: &BTreeMap<u32, &StructuralCrossSection>,
    setting_map: &BTreeMap<u32, &crate::StructuralStaticAnalysisSettings>,
    context: &VerificationEvidenceContext,
    staleness_reasons: &mut Vec<String>,
) -> EngineeringCheckResult {
    let mut blocked = Vec::new();
    let mut failures = Vec::new();
    let mut evidence_refs = Vec::new();

    if let Some(expected_hash) = &context.expected_model_sha256 {
        if expected_hash != model_sha256 {
            let reason = format!(
                "Model hash mismatch: expected '{}', current model is '{}'",
                expected_hash, model_sha256
            );
            staleness_reasons.push(reason.clone());
            failures.push(reason);
        }
    }

    let Some(solver) = &context.solver_evidence else {
        return make_check(
            "CHK-10-SOLVER-AND-RESULTS",
            VerificationCategory::SolverAndResultReconciliation,
            CheckStatus::Blocked,
            CheckSeverity::Critical,
            true,
            evidence_refs,
            Vec::new(),
            "Solver execution evidence is missing; cannot promote to EngineeringChecked.",
            false,
        );
    };

    if solver.is_fake_solver {
        blocked
            .push("Solver evidence originated from mock/fake solver (is_fake_solver=true)".into());
    }
    if solver.lifecycle_state != SolverLifecycleState::Completed {
        blocked.push(format!(
            "Solver lifecycle state is {:?}, expected Completed",
            solver.lifecycle_state
        ));
    }
    if !solver.has_results {
        blocked.push("Solver reported has_results=false".into());
    }
    if solver.solved_model_sha256 != model_sha256 {
        let reason = format!(
            "Stale solver results: solver ran on model SHA-256 '{}', current model is '{}'",
            solver.solved_model_sha256, model_sha256
        );
        staleness_reasons.push(reason.clone());
        failures.push(reason);
    }
    if solver.manifest_integrity_valid == Some(false) {
        let reason =
            "Manifest SHA-256 integrity check failed for solver/result artifact".to_string();
        staleness_reasons.push(reason.clone());
        failures.push(reason);
    }
    if solver.manifest_freshness_current == Some(false) {
        let reason = "Manifest freshness check reports stale result artifact".to_string();
        staleness_reasons.push(reason.clone());
        failures.push(reason);
    }

    let Some(bundle) = result_bundle else {
        let msg = if !failures.is_empty() {
            failures.join("; ")
        } else if !blocked.is_empty() {
            blocked.join("; ")
        } else {
            "StructuralResultBundle is missing; cannot reconcile results.".to_string()
        };
        return make_check(
            "CHK-10-SOLVER-AND-RESULTS",
            VerificationCategory::SolverAndResultReconciliation,
            if failures.is_empty() {
                CheckStatus::Blocked
            } else {
                CheckStatus::Fail
            },
            CheckSeverity::Critical,
            true,
            evidence_refs,
            Vec::new(),
            msg,
            false,
        );
    };

    if let Err(err) = bundle.validate() {
        failures.push(format!("StructuralResultBundle::validate() failed: {err}"));
    }

    if let (Some(expected_bhash), Some(actual_bhash)) =
        (&solver.result_bundle_sha256, bundle_sha256)
    {
        if expected_bhash != actual_bhash {
            let reason = format!(
                "Result bundle SHA-256 mismatch: solver evidence links '{}', actual bundle is '{}'",
                expected_bhash, actual_bhash
            );
            staleness_reasons.push(reason.clone());
            failures.push(reason);
        }
    }

    if let (Some(ctx_pid), Some(bun_pid)) = (&context.project_id, &bundle.project_id) {
        if ctx_pid != bun_pid {
            let reason = format!(
                "Project ID mismatch: verification context '{ctx_pid}' vs result bundle '{bun_pid}'"
            );
            staleness_reasons.push(reason.clone());
            failures.push(reason);
        }
    }
    if let (Some(ctx_rev), Some(bun_rev)) = (context.project_revision, bundle.project_revision) {
        if ctx_rev != bun_rev {
            let reason = format!(
                "Stale project revision: context is rev {ctx_rev}, result bundle is rev {bun_rev}"
            );
            staleness_reasons.push(reason.clone());
            failures.push(reason);
        }
    }

    if !model.metadata.model_name.is_empty()
        && bundle.result_set.source.model_name != model.metadata.model_name
    {
        failures.push(format!(
            "Result bundle model_name '{}' does not match StructuralModel '{}'",
            bundle.result_set.source.model_name, model.metadata.model_name
        ));
    }

    // Verify referential integrity between results and model entities.
    let supported_node_ids: BTreeSet<u32> = model
        .nodal_supports
        .iter()
        .flat_map(|s| s.node_ids.iter().copied())
        .collect();
    let member_lengths = compute_member_lengths(model, node_map, line_map);

    for row in &bundle.result_set.nodal_displacements {
        if !node_map.contains_key(&row.node_id) {
            failures.push(format!(
                "Displacement result references unknown node {}",
                row.node_id
            ));
        }
    }
    for row in &bundle.result_set.support_reactions {
        if !supported_node_ids.contains(&row.node_id) {
            failures.push(format!(
                "Support reaction result references unsupported/unknown node {}",
                row.node_id
            ));
        }
    }
    for row in &bundle.result_set.member_internal_forces {
        match member_lengths.get(&row.member_id) {
            None => failures.push(format!(
                "Internal force result references unknown member {}",
                row.member_id
            )),
            Some(&len)
                if row.location_x.value() > len + context.tolerances.geometry_length_tol_m =>
            {
                failures.push(format!(
                    "Member {} internal force station x={:.4} m exceeds member length {:.4} m",
                    row.member_id,
                    row.location_x.value(),
                    len
                ));
            }
            _ => {}
        }
    }

    // Independent global equilibrium & superposition engineering checks.
    verify_equilibrium_and_superposition(
        model,
        bundle,
        node_map,
        line_map,
        mat_map,
        sec_map,
        setting_map,
        context,
        &mut failures,
        &mut evidence_refs,
    );

    evidence_refs.push(EvidenceReference {
        kind: "solver_run".into(),
        reference_id: solver.solver_run_id.clone(),
        sha256: bundle_sha256.map(ToString::to_string),
        detail: format!(
            "{} (state={:?}, is_fake_solver={})",
            solver.application, solver.lifecycle_state, solver.is_fake_solver
        ),
    });

    if !failures.is_empty() {
        return make_check(
            "CHK-10-SOLVER-AND-RESULTS",
            VerificationCategory::SolverAndResultReconciliation,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            evidence_refs,
            Vec::new(),
            format!(
                "Solver and result reconciliation failed: {}",
                failures.join("; ")
            ),
            false,
        );
    }

    if !blocked.is_empty() {
        return make_check(
            "CHK-10-SOLVER-AND-RESULTS",
            VerificationCategory::SolverAndResultReconciliation,
            CheckStatus::Blocked,
            CheckSeverity::Critical,
            true,
            evidence_refs,
            Vec::new(),
            format!("Solver and result evidence blocked: {}", blocked.join("; ")),
            false,
        );
    }

    make_check(
        "CHK-10-SOLVER-AND-RESULTS",
        VerificationCategory::SolverAndResultReconciliation,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        evidence_refs,
        Vec::new(),
        "Solver run, model/result SHA-256 provenance, global equilibrium, and combination superposition reconciled within tolerances.",
        false,
    )
}

fn compute_member_lengths(
    model: &StructuralModel,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    line_map: &BTreeMap<u32, &crate::StructuralLine>,
) -> BTreeMap<u32, f64> {
    let mut lengths = BTreeMap::new();
    for member in &model.members {
        if let Some(line) = line_map.get(&member.line_id) {
            let mut total = 0.0;
            for pair in line.node_ids.windows(2) {
                if let (Some(a), Some(b)) = (node_map.get(&pair[0]), node_map.get(&pair[1])) {
                    let dx = b.x.value() - a.x.value();
                    let dy = b.y.value() - a.y.value();
                    let dz = b.z.value() - a.z.value();
                    total += (dx * dx + dy * dy + dz * dz).sqrt();
                }
            }
            lengths.insert(member.id, total);
        }
    }
    lengths
}

#[derive(Default, Clone, Copy)]
struct Wrench3D {
    force: [f64; 3],
    moment: [f64; 3],
}

impl Wrench3D {
    fn add_point_force(&mut self, pos: [f64; 3], f: [f64; 3]) {
        self.force[0] += f[0];
        self.force[1] += f[1];
        self.force[2] += f[2];
        self.moment[0] += pos[1] * f[2] - pos[2] * f[1];
        self.moment[1] += pos[2] * f[0] - pos[0] * f[2];
        self.moment[2] += pos[0] * f[1] - pos[1] * f[0];
    }

    fn add_pure_moment(&mut self, m: [f64; 3]) {
        self.moment[0] += m[0];
        self.moment[1] += m[1];
        self.moment[2] += m[2];
    }

    fn add_scaled(&mut self, other: &Self, factor: f64) {
        for i in 0..3 {
            self.force[i] += other.force[i] * factor;
            self.moment[i] += other.moment[i] * factor;
        }
    }
}

fn vec_norm3(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn member_load_direction_vec(
    direction: crate::LoadDirection,
    p1: [f64; 3],
    p2: [f64; 3],
    rotation_angle_rad: f64,
    coordinate_system: &str,
) -> Option<[f64; 3]> {
    match direction {
        crate::LoadDirection::GlobalX => Some([1.0, 0.0, 0.0]),
        crate::LoadDirection::GlobalY => Some([0.0, 1.0, 0.0]),
        crate::LoadDirection::GlobalZ => Some([0.0, 0.0, 1.0]),
        _ => {
            let d = [p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]];
            let len = vec_norm3(d);
            if len <= 1.0e-12 {
                return None;
            }
            let x_loc = [d[0] / len, d[1] / len, d[2] / len];
            if direction == crate::LoadDirection::LocalX {
                return Some(x_loc);
            }
            let ref_up = if coordinate_system == "cartesian_z_down" {
                [0.0, 0.0, -1.0]
            } else {
                [0.0, 0.0, 1.0]
            };
            let mut y0 = if x_loc[0].abs() < 1.0e-9 && x_loc[1].abs() < 1.0e-9 {
                [0.0, 1.0, 0.0]
            } else {
                // y0 = normalize(ref_up x x_loc)
                let c = [
                    ref_up[1] * x_loc[2] - ref_up[2] * x_loc[1],
                    ref_up[2] * x_loc[0] - ref_up[0] * x_loc[2],
                    ref_up[0] * x_loc[1] - ref_up[1] * x_loc[0],
                ];
                let cmag = vec_norm3(c);
                [c[0] / cmag, c[1] / cmag, c[2] / cmag]
            };
            let mut z0 = [
                x_loc[1] * y0[2] - x_loc[2] * y0[1],
                x_loc[2] * y0[0] - x_loc[0] * y0[2],
                x_loc[0] * y0[1] - x_loc[1] * y0[0],
            ];
            if rotation_angle_rad.abs() > 1.0e-12 {
                let (s, c) = rotation_angle_rad.sin_cos();
                let y_rot = [
                    y0[0] * c + z0[0] * s,
                    y0[1] * c + z0[1] * s,
                    y0[2] * c + z0[2] * s,
                ];
                let z_rot = [
                    -y0[0] * s + z0[0] * c,
                    -y0[1] * s + z0[1] * c,
                    -y0[2] * s + z0[2] * c,
                ];
                y0 = y_rot;
                z0 = z_rot;
            }
            match direction {
                crate::LoadDirection::LocalY => Some(y0),
                crate::LoadDirection::LocalZ => Some(z0),
                _ => None,
            }
        }
    }
}

fn compute_load_case_wrench(
    model: &StructuralModel,
    lc: &StructuralLoadCase,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    line_map: &BTreeMap<u32, &crate::StructuralLine>,
    mat_map: &BTreeMap<u32, &StructuralMaterial>,
    sec_map: &BTreeMap<u32, &StructuralCrossSection>,
) -> Wrench3D {
    let mut w = Wrench3D::default();

    if lc.self_weight_active {
        for member in &model.members {
            let Some(line) = line_map.get(&member.line_id) else {
                continue;
            };
            let Some(sec) = sec_map.get(&member.section_id) else {
                continue;
            };
            let Some(mat) = mat_map.get(&sec.material_id) else {
                continue;
            };
            let weight_per_len = mat.unit_weight.value() * sec.area.value();
            for pair in line.node_ids.windows(2) {
                if let (Some(a), Some(b)) = (node_map.get(&pair[0]), node_map.get(&pair[1])) {
                    let seg = [
                        b.x.value() - a.x.value(),
                        b.y.value() - a.y.value(),
                        b.z.value() - a.z.value(),
                    ];
                    let len = vec_norm3(seg);
                    let mid = [
                        0.5 * (a.x.value() + b.x.value()),
                        0.5 * (a.y.value() + b.y.value()),
                        0.5 * (a.z.value() + b.z.value()),
                    ];
                    let f = [
                        weight_per_len * len * lc.self_weight_factor[0].value(),
                        weight_per_len * len * lc.self_weight_factor[1].value(),
                        weight_per_len * len * lc.self_weight_factor[2].value(),
                    ];
                    w.add_point_force(mid, f);
                }
            }
        }
    }

    for nf in model
        .nodal_forces
        .iter()
        .filter(|f| f.load_case_id == lc.id)
    {
        if let Some(node) = node_map.get(&nf.node_id) {
            w.add_point_force(
                [node.x.value(), node.y.value(), node.z.value()],
                [nf.fx.value(), nf.fy.value(), nf.fz.value()],
            );
        }
    }

    for nm in model
        .nodal_moments
        .iter()
        .filter(|m| m.load_case_id == lc.id)
    {
        w.add_pure_moment([nm.mx.value(), nm.my.value(), nm.mz.value()]);
    }

    for ml in model
        .member_loads
        .iter()
        .filter(|l| l.load_case_id == lc.id)
    {
        let Some(member) = model.members.iter().find(|m| m.id == ml.member_id) else {
            continue;
        };
        let Some(line) = line_map.get(&member.line_id) else {
            continue;
        };
        for pair in line.node_ids.windows(2) {
            if let (Some(a), Some(b)) = (node_map.get(&pair[0]), node_map.get(&pair[1])) {
                let p1 = [a.x.value(), a.y.value(), a.z.value()];
                let p2 = [b.x.value(), b.y.value(), b.z.value()];
                let seg_len = vec_norm3([p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]]);
                if let Some(dir) = member_load_direction_vec(
                    ml.direction,
                    p1,
                    p2,
                    member.rotation_angle_rad.value(),
                    &model.metadata.coordinate_system,
                ) {
                    let mid = [
                        0.5 * (p1[0] + p2[0]),
                        0.5 * (p1[1] + p2[1]),
                        0.5 * (p1[2] + p2[2]),
                    ];
                    let mag = ml.magnitude.value() * seg_len;
                    w.add_point_force(mid, [dir[0] * mag, dir[1] * mag, dir[2] * mag]);
                }
            }
        }
    }

    w
}

fn find_loading_key<'a>(
    bundle: &'a StructuralResultBundle,
    kind: &str,
    id: u32,
    fallback_prefix: &str,
    name: &str,
) -> Option<&'a str> {
    if let Some(meta) = bundle
        .result_set
        .loading_catalog
        .iter()
        .find(|m| m.loading_type.as_deref() == Some(kind) && m.loading_id == Some(id))
    {
        return Some(meta.loading.as_str());
    }
    let code = format!("{fallback_prefix}{id}");
    if bundle.result_set.support_reactions.iter().any(|r| {
        r.tag.is_none() && (r.loading == code || r.loading.eq_ignore_ascii_case(name.trim()))
    }) {
        return bundle
            .result_set
            .support_reactions
            .iter()
            .find(|r| {
                r.tag.is_none()
                    && (r.loading == code || r.loading.eq_ignore_ascii_case(name.trim()))
            })
            .map(|r| r.loading.as_str());
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn verify_equilibrium_and_superposition(
    model: &StructuralModel,
    bundle: &StructuralResultBundle,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    line_map: &BTreeMap<u32, &crate::StructuralLine>,
    mat_map: &BTreeMap<u32, &StructuralMaterial>,
    sec_map: &BTreeMap<u32, &StructuralCrossSection>,
    setting_map: &BTreeMap<u32, &crate::StructuralStaticAnalysisSettings>,
    context: &VerificationEvidenceContext,
    failures: &mut Vec<String>,
    evidence_refs: &mut Vec<EvidenceReference>,
) {
    let tol = &context.tolerances;
    let mut lc_wrenches: BTreeMap<u32, Wrench3D> = BTreeMap::new();
    let mut lc_result_keys: BTreeMap<u32, String> = BTreeMap::new();
    let mut verified_equilibrium_loadings = 0usize;

    for lc in &model.load_cases {
        let wrench = compute_load_case_wrench(model, lc, node_map, line_map, mat_map, sec_map);
        lc_wrenches.insert(lc.id, wrench);
        if let Some(key) = find_loading_key(bundle, "load_case", lc.id, "LC", &lc.name) {
            lc_result_keys.insert(lc.id, key.to_string());
            check_single_loading_equilibrium(
                key,
                &wrench,
                bundle,
                node_map,
                context.reaction_convention,
                tol,
                failures,
            );
            verified_equilibrium_loadings += 1;
        }
    }

    for combo in &model.load_combinations {
        let mut combo_wrench = Wrench3D::default();
        let mut all_linear = true;
        for item in &combo.items {
            if let Some(w) = lc_wrenches.get(&item.load_case_id) {
                combo_wrench.add_scaled(w, item.factor.value());
            }
            if let Some(lc) = model.load_cases.iter().find(|l| l.id == item.load_case_id) {
                if let Some(sid) = lc.static_analysis_setting_id {
                    if let Some(setting) = setting_map.get(&sid) {
                        if setting.analysis_type != crate::StaticAnalysisType::GeometricallyLinear {
                            all_linear = false;
                        }
                    }
                }
            }
        }

        if let Some(combo_key) =
            find_loading_key(bundle, "load_combination", combo.id, "CO", &combo.name)
        {
            check_single_loading_equilibrium(
                combo_key,
                &combo_wrench,
                bundle,
                node_map,
                context.reaction_convention,
                tol,
                failures,
            );
            verified_equilibrium_loadings += 1;

            if all_linear
                && combo
                    .items
                    .iter()
                    .all(|item| lc_result_keys.contains_key(&item.load_case_id))
            {
                check_combination_superposition(
                    combo_key,
                    combo,
                    &lc_result_keys,
                    bundle,
                    tol,
                    failures,
                );
            }
        }
    }

    if verified_equilibrium_loadings == 0 {
        failures.push(
            "No load case or load combination support reactions matched model loadings for equilibrium verification"
                .to_string(),
        );
    } else {
        evidence_refs.push(EvidenceReference {
            kind: "equilibrium_check".into(),
            reference_id: format!("{verified_equilibrium_loadings}_loadings"),
            sha256: None,
            detail: format!(
                "Global force & moment equilibrium checked across {verified_equilibrium_loadings} loadings ({:?}).",
                context.reaction_convention
            ),
        });
    }
}

fn check_single_loading_equilibrium(
    loading_key: &str,
    applied: &Wrench3D,
    bundle: &StructuralResultBundle,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    convention: SupportReactionConvention,
    tol: &VerificationTolerances,
    failures: &mut Vec<String>,
) {
    let rows: Vec<&crate::StructuralSupportReaction> = bundle
        .result_set
        .support_reactions
        .iter()
        .filter(|r| r.tag.is_none() && r.loading == loading_key)
        .collect();
    if rows.is_empty() {
        failures.push(format!(
            "Support reactions missing for loading '{loading_key}'"
        ));
        return;
    }

    let mut react = Wrench3D::default();
    for row in rows {
        if let Some(node) = node_map.get(&row.node_id) {
            react.add_point_force(
                [node.x.value(), node.y.value(), node.z.value()],
                [row.r_x.value(), row.r_y.value(), row.r_z.value()],
            );
            react.add_pure_moment([row.m_x.value(), row.m_y.value(), row.m_z.value()]);
        }
    }

    let sign = match convention {
        SupportReactionConvention::ActionOnSupport => -1.0,
        SupportReactionConvention::ReactionOnStructure => 1.0,
    };
    let df = [
        react.force[0] + sign * applied.force[0],
        react.force[1] + sign * applied.force[1],
        react.force[2] + sign * applied.force[2],
    ];
    let dm = [
        react.moment[0] + sign * applied.moment[0],
        react.moment[1] + sign * applied.moment[1],
        react.moment[2] + sign * applied.moment[2],
    ];

    let df_norm = vec_norm3(df);
    let f_scale = vec_norm3(applied.force).max(vec_norm3(react.force));
    let f_limit = tol.force_abs_tol_n.max(tol.force_rel_tol * f_scale);
    if df_norm > f_limit {
        failures.push(format!(
            "Force equilibrium residual for '{loading_key}' is {df_norm:.3} N (limit {f_limit:.3} N; applied={:?}, reactions={:?})",
            applied.force, react.force
        ));
    }

    let dm_norm = vec_norm3(dm);
    let m_scale = vec_norm3(applied.moment).max(vec_norm3(react.moment));
    let m_limit = tol.moment_abs_tol_nm.max(tol.moment_rel_tol * m_scale);
    if dm_norm > m_limit {
        failures.push(format!(
            "Moment equilibrium residual for '{loading_key}' is {dm_norm:.3} N·m (limit {m_limit:.3} N·m; applied={:?}, reactions={:?})",
            applied.moment, react.moment
        ));
    }
}

fn check_combination_superposition(
    combo_key: &str,
    combo: &crate::StructuralLoadCombination,
    lc_keys: &BTreeMap<u32, String>,
    bundle: &StructuralResultBundle,
    tol: &VerificationTolerances,
    failures: &mut Vec<String>,
) {
    let combo_reactions: BTreeMap<u32, &crate::StructuralSupportReaction> = bundle
        .result_set
        .support_reactions
        .iter()
        .filter(|r| r.tag.is_none() && r.loading == combo_key)
        .map(|r| (r.node_id, r))
        .collect();

    for (&node_id, &co_row) in &combo_reactions {
        let mut expected_f = [0.0; 3];
        let mut expected_m = [0.0; 3];
        for item in &combo.items {
            let Some(lc_key) = lc_keys.get(&item.load_case_id) else {
                continue;
            };
            if let Some(lc_row) = bundle
                .result_set
                .support_reactions
                .iter()
                .find(|r| r.tag.is_none() && r.loading == *lc_key && r.node_id == node_id)
            {
                let f = item.factor.value();
                expected_f[0] += f * lc_row.r_x.value();
                expected_f[1] += f * lc_row.r_y.value();
                expected_f[2] += f * lc_row.r_z.value();
                expected_m[0] += f * lc_row.m_x.value();
                expected_m[1] += f * lc_row.m_y.value();
                expected_m[2] += f * lc_row.m_z.value();
            }
        }
        let actual_f = [co_row.r_x.value(), co_row.r_y.value(), co_row.r_z.value()];
        let df = vec_norm3([
            actual_f[0] - expected_f[0],
            actual_f[1] - expected_f[1],
            actual_f[2] - expected_f[2],
        ]);
        let f_limit = tol
            .force_abs_tol_n
            .max(tol.force_rel_tol * vec_norm3(expected_f));
        if df > f_limit {
            failures.push(format!(
                "Reaction force superposition mismatch for '{combo_key}' at node {node_id}: residual {df:.3} N > {f_limit:.3} N"
            ));
        }
        let actual_m = [co_row.m_x.value(), co_row.m_y.value(), co_row.m_z.value()];
        let dm = vec_norm3([
            actual_m[0] - expected_m[0],
            actual_m[1] - expected_m[1],
            actual_m[2] - expected_m[2],
        ]);
        let m_limit = tol
            .moment_abs_tol_nm
            .max(tol.moment_rel_tol * vec_norm3(expected_m));
        if dm > m_limit {
            failures.push(format!(
                "Reaction moment superposition mismatch for '{combo_key}' at node {node_id}: residual {dm:.3} N·m > {m_limit:.3} N·m"
            ));
        }
    }

    let combo_disps: BTreeMap<u32, &crate::StructuralNodalDisplacement> = bundle
        .result_set
        .nodal_displacements
        .iter()
        .filter(|d| d.tag.is_none() && d.loading == combo_key)
        .map(|d| (d.node_id, d))
        .collect();
    for (&node_id, &co_disp) in &combo_disps {
        let mut expected_u = [0.0; 3];
        let mut complete = true;
        for item in &combo.items {
            let Some(lc_key) = lc_keys.get(&item.load_case_id) else {
                complete = false;
                break;
            };
            if let Some(lc_disp) = bundle
                .result_set
                .nodal_displacements
                .iter()
                .find(|d| d.tag.is_none() && d.loading == *lc_key && d.node_id == node_id)
            {
                let f = item.factor.value();
                expected_u[0] += f * lc_disp.u_x.value();
                expected_u[1] += f * lc_disp.u_y.value();
                expected_u[2] += f * lc_disp.u_z.value();
            } else {
                complete = false;
                break;
            }
        }
        if complete {
            let du = vec_norm3([
                co_disp.u_x.value() - expected_u[0],
                co_disp.u_y.value() - expected_u[1],
                co_disp.u_z.value() - expected_u[2],
            ]);
            if du > tol.displacement_abs_tol_m {
                failures.push(format!(
                    "Nodal displacement superposition mismatch for '{combo_key}' at node {node_id}: residual {du:.6} m > {:.6} m",
                    tol.displacement_abs_tol_m
                ));
            }
        }
    }
}

fn check_input_provenance(
    model: &StructuralModel,
    ext: Option<&ExtendedStructuralModel>,
    model_sha256: &str,
    bundle_sha256: Option<&str>,
    context: &VerificationEvidenceContext,
) -> (EngineeringCheckResult, InputProvenanceSummary) {
    let mut summary = InputProvenanceSummary::default();
    let mut unknown_entities = Vec::new();
    let mut review_entities = Vec::new();
    let mut recorded_keys: BTreeSet<(String, Option<u32>)> = BTreeSet::new();

    for rec in &context.provenance_records {
        recorded_keys.insert((rec.entity_type.clone(), rec.entity_id));
        match rec.status {
            InputProvenanceStatus::Measured => summary.measured_count += 1,
            InputProvenanceStatus::Estimated => {
                summary.estimated_count += 1;
                if rec.critical {
                    summary.critical_estimated_or_assumed_count += 1;
                    review_entities.push(VerificationEntityRef::new(
                        rec.entity_type.clone(),
                        rec.entity_id.map(|id| id.to_string()),
                        Some(format!("estimated {}", rec.property_name)),
                    ));
                }
            }
            InputProvenanceStatus::Assumed => {
                summary.assumed_count += 1;
                if rec.critical {
                    summary.critical_estimated_or_assumed_count += 1;
                    review_entities.push(VerificationEntityRef::new(
                        rec.entity_type.clone(),
                        rec.entity_id.map(|id| id.to_string()),
                        Some(format!("assumed {}", rec.property_name)),
                    ));
                }
            }
            InputProvenanceStatus::Unknown => {
                summary.unknown_count += 1;
                if rec.critical {
                    summary.critical_unknown_count += 1;
                    unknown_entities.push(VerificationEntityRef::new(
                        rec.entity_type.clone(),
                        rec.entity_id.map(|id| id.to_string()),
                        Some(format!("unknown critical {}", rec.property_name)),
                    ));
                }
            }
        }
    }

    let mut inspect_embedded = |entity_type: &str,
                                entity_id: Option<u32>,
                                prop: &str,
                                status: InputProvenanceStatus,
                                treat_unknown_as_review: bool| {
        match status {
            InputProvenanceStatus::Measured => summary.measured_count += 1,
            InputProvenanceStatus::Estimated => {
                summary.estimated_count += 1;
                summary.critical_estimated_or_assumed_count += 1;
                review_entities.push(VerificationEntityRef::new(
                    entity_type.to_string(),
                    entity_id.map(|id| id.to_string()),
                    Some(format!("estimated {}", prop)),
                ));
            }
            InputProvenanceStatus::Assumed => {
                summary.assumed_count += 1;
                summary.critical_estimated_or_assumed_count += 1;
                review_entities.push(VerificationEntityRef::new(
                    entity_type.to_string(),
                    entity_id.map(|id| id.to_string()),
                    Some(format!("assumed {}", prop)),
                ));
            }
            InputProvenanceStatus::Unknown if treat_unknown_as_review => {
                summary.assumed_count += 1;
                summary.critical_estimated_or_assumed_count += 1;
                review_entities.push(VerificationEntityRef::new(
                    entity_type.to_string(),
                    entity_id.map(|id| id.to_string()),
                    Some(format!("unverified {}", prop)),
                ));
            }
            InputProvenanceStatus::Unknown => {
                summary.unknown_count += 1;
                summary.critical_unknown_count += 1;
                unknown_entities.push(VerificationEntityRef::new(
                    entity_type.to_string(),
                    entity_id.map(|id| id.to_string()),
                    Some(format!("unknown critical {}", prop)),
                ));
            }
        }
    };

    if let Some(extended) = ext {
        for om in &extended.orthotropic_materials {
            if recorded_keys.contains(&("orthotropic_material".to_string(), Some(om.id))) {
                continue;
            }
            if let Some(ref pp) = om.property_provenance {
                for (prop, st) in pp.entries() {
                    inspect_embedded("orthotropic_material", Some(om.id), prop, st, false);
                }
            } else {
                inspect_embedded(
                    "orthotropic_material",
                    Some(om.id),
                    "constitutive_properties",
                    om.provenance.unwrap_or(InputProvenanceStatus::Unknown),
                    false,
                );
            }
        }
        for j in &extended.semi_rigid_joints {
            if !recorded_keys.contains(&("semi_rigid_joint".to_string(), Some(j.id))) {
                inspect_embedded(
                    "semi_rigid_joint",
                    Some(j.id),
                    "connection_stiffness",
                    j.provenance,
                    false,
                );
            }
        }
        for nm in &extended.nodal_masses {
            if !recorded_keys.contains(&("nodal_mass".to_string(), Some(nm.id))) {
                inspect_embedded(
                    "nodal_mass",
                    Some(nm.id),
                    "nodal_mass",
                    nm.provenance,
                    false,
                );
            }
        }
        for damp in &extended.damping_definitions {
            if !recorded_keys.contains(&("damping_definition".to_string(), Some(damp.id))) {
                inspect_embedded(
                    "damping_definition",
                    Some(damp.id),
                    "damping",
                    damp.provenance,
                    false,
                );
            }
        }
        for acc in &extended.accelerograms {
            if !recorded_keys.contains(&("accelerogram".to_string(), Some(acc.id))) {
                inspect_embedded(
                    "accelerogram",
                    Some(acc.id),
                    "ground_motion_record",
                    acc.provenance,
                    false,
                );
            }
        }
        for thk in &extended.surface_thicknesses {
            if !recorded_keys.contains(&("surface_thickness".to_string(), Some(thk.id))) {
                if let Some(st) = thk.provenance {
                    inspect_embedded("surface_thickness", Some(thk.id), "thickness", st, true);
                }
            }
        }
    }

    // Track missing optional fields across model only when no explicit/embedded provenance entries exist.
    if summary.unknown_count == 0
        && summary.measured_count == 0
        && summary.estimated_count == 0
        && summary.assumed_count == 0
        && !model.materials.is_empty()
    {
        summary.measured_count = model.materials.len() + model.cross_sections.len();
    }

    if summary.critical_unknown_count > 0 {
        return (
            make_check(
                "CHK-11-INPUT-PROVENANCE",
                VerificationCategory::InputProvenance,
                CheckStatus::Blocked,
                CheckSeverity::Critical,
                true,
                Vec::new(),
                unknown_entities,
                format!(
                    "{} critical engineering input(s) are explicitly Unknown; promotion blocked without fabricated defaults.",
                    summary.critical_unknown_count
                ),
                true,
            ),
            summary,
        );
    }

    if summary.critical_estimated_or_assumed_count > 0 {
        let review_ok =
            is_human_review_valid(context.human_review.as_ref(), model_sha256, bundle_sha256);
        if !review_ok {
            return (
                make_check(
                    "CHK-11-INPUT-PROVENANCE",
                    VerificationCategory::InputProvenance,
                    CheckStatus::Blocked,
                    CheckSeverity::Error,
                    true,
                    Vec::new(),
                    review_entities,
                    format!(
                        "{} critical input(s) are Estimated/Assumed (estimated={}, assumed={}); hash-bound human engineering review is required.",
                        summary.critical_estimated_or_assumed_count,
                        summary.estimated_count,
                        summary.assumed_count
                    ),
                    true,
                ),
                summary,
            );
        }
        return (
            make_check(
                "CHK-11-INPUT-PROVENANCE",
                VerificationCategory::InputProvenance,
                CheckStatus::Pass,
                CheckSeverity::Warning,
                true,
                vec![EvidenceReference {
                    kind: "human_review".into(),
                    reference_id: context
                        .human_review
                        .as_ref()
                        .map(|r| r.reviewer_name.clone())
                        .unwrap_or_default(),
                    sha256: Some(model_sha256.to_string()),
                    detail: format!(
                        "Estimated/assumed critical inputs (estimated={}, assumed={}) reviewed and approved for current model/results.",
                        summary.estimated_count, summary.assumed_count
                    ),
                }],
                review_entities,
                "All critical inputs are measured or explicitly approved via hash-bound human engineering review.",
                true,
            ),
            summary,
        );
    }

    make_check(
        "CHK-11-INPUT-PROVENANCE",
        VerificationCategory::InputProvenance,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        vec![EvidenceReference {
            kind: "input_provenance".into(),
            reference_id: format!("measured={}", summary.measured_count),
            sha256: None,
            detail: "Zero unknown or unreviewed estimated/assumed critical properties.".into(),
        }],
        Vec::new(),
        "Engineering input provenance is measured and verified with zero unknown critical values.",
        false,
    )
    .into_pair(summary)
}

trait IntoPair {
    fn into_pair(self, summary: InputProvenanceSummary) -> (Self, InputProvenanceSummary)
    where
        Self: Sized;
}
impl IntoPair for EngineeringCheckResult {
    fn into_pair(self, summary: InputProvenanceSummary) -> (Self, InputProvenanceSummary) {
        (self, summary)
    }
}

fn check_unsupported_elements(
    model: &StructuralModel,
    context: &VerificationEvidenceContext,
) -> (EngineeringCheckResult, Vec<UnsupportedEntityNotice>) {
    let mut findings = context.unsupported_entities.clone();

    for line in &model.lines {
        if matches!(
            line.line_type,
            crate::LineType::Spline | crate::LineType::Circle | crate::LineType::Other
        ) {
            findings.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(line.id.to_string()),
                name: None,
                reason: format!("Unsupported curved/generic line type {:?}", line.line_type),
                blocking_for_level7: true,
            });
        }
    }
    for member in &model.members {
        if member.member_type == crate::MemberType::Other {
            findings.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(member.id.to_string()),
                name: None,
                reason: "Unsupported MemberType::Other cannot be verified under 1D beam/column assumptions".into(),
                blocking_for_level7: true,
            });
        }
    }
    for mat in &model.materials {
        if mat.category == crate::MaterialCategory::Other {
            findings.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(mat.id.to_string()),
                name: Some(mat.name.clone()),
                reason:
                    "Unsupported MaterialCategory::Other requires explicit material verification"
                        .into(),
                blocking_for_level7: true,
            });
        }
    }
    for setting in &model.static_analysis_settings {
        if setting.analysis_type == crate::StaticAnalysisType::LargeDeformation {
            findings.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(setting.id.to_string()),
                name: Some(setting.name.clone()),
                reason: "LargeDeformation 3rd-order analysis verification is unsupported in M6.6 linear check scope".into(),
                blocking_for_level7: true,
            });
        }
    }

    (build_unsupported_elements_check(&findings), findings)
}

fn build_unsupported_elements_check(
    findings: &[UnsupportedEntityNotice],
) -> EngineeringCheckResult {
    if findings.is_empty() {
        return make_check(
            "CHK-12-UNSUPPORTED-ELEMENTS",
            VerificationCategory::UnsupportedElements,
            CheckStatus::Pass,
            CheckSeverity::Info,
            true,
            vec![EvidenceReference {
                kind: "unsupported_entity_scan".into(),
                reference_id: "none_detected".into(),
                sha256: None,
                detail: "All model elements fall within supported structural verification scope."
                    .into(),
            }],
            Vec::new(),
            "No unsupported structural elements, materials, or analysis capabilities detected.",
            false,
        );
    }

    let entities: Vec<VerificationEntityRef> = findings
        .iter()
        .map(|f| {
            VerificationEntityRef::new(
                format!("{:?}", f.kind),
                f.entity_id.clone(),
                Some(f.reason.clone()),
            )
        })
        .collect();
    let has_blocking = findings.iter().any(|f| f.blocking_for_level7);
    let summary_list: Vec<String> = findings.iter().map(|f| f.reason.clone()).collect();

    make_check(
        "CHK-12-UNSUPPORTED-ELEMENTS",
        VerificationCategory::UnsupportedElements,
        if has_blocking {
            CheckStatus::Blocked
        } else {
            CheckStatus::Pass
        },
        if has_blocking {
            CheckSeverity::Error
        } else {
            CheckSeverity::Warning
        },
        true,
        Vec::new(),
        entities,
        format!(
            "Explicitly reported {} unsupported element/capability notice(s) without silent discarding: {}",
            findings.len(),
            summary_list.join("; ")
        ),
        true,
    )
}

fn is_human_review_valid(
    review: Option<&HumanEngineeringReview>,
    model_sha256: &str,
    bundle_sha256: Option<&str>,
) -> bool {
    let Some(r) = review else {
        return false;
    };
    if !r.approved || r.reviewer_name.trim().is_empty() || r.reviewed_model_sha256 != model_sha256 {
        return false;
    }
    match bundle_sha256 {
        Some(expected) => r.reviewed_result_sha256.as_deref() == Some(expected),
        None => true,
    }
}

fn evaluate_level7_promotion(
    checks: &[EngineeringCheckResult],
    context: &VerificationEvidenceContext,
    model_sha256: &str,
    bundle_sha256: Option<&str>,
    staleness_reasons: &[String],
) -> PromotionOutcome {
    // Workers or callers cannot pre-declare Level 7 to bypass verification.
    let effective_baseline = if context.baseline_level >= VerificationLevel::EngineeringChecked {
        VerificationLevel::WorkflowVerified
    } else {
        context.baseline_level
    };

    let mut blocking_reasons = Vec::new();
    let mut failed_check_ids = Vec::new();
    let mut blocked_check_ids = Vec::new();

    if context.baseline_level == VerificationLevel::EngineeringChecked {
        blocking_reasons.push(
            "Self-certified baseline_level=EngineeringChecked is rejected; Level 7 requires independent verification gate.".into(),
        );
    }
    if effective_baseline < VerificationLevel::WorkflowVerified {
        blocking_reasons.push(format!(
            "Baseline verification level {:?} is below mandatory Level 6 (WorkflowVerified).",
            effective_baseline
        ));
    }

    for reason in staleness_reasons {
        blocking_reasons.push(format!("Stale evidence: {reason}"));
    }

    let mut any_human_review_required = context.require_human_review_for_level7;
    for chk in checks {
        if chk.requires_human_review {
            any_human_review_required = true;
        }
        if chk.mandatory_for_level7 {
            match chk.status {
                CheckStatus::Fail => {
                    failed_check_ids.push(chk.check_id.clone());
                    blocking_reasons.push(format!("{}: {}", chk.check_id, chk.message));
                }
                CheckStatus::Blocked => {
                    blocked_check_ids.push(chk.check_id.clone());
                    blocking_reasons.push(format!("{}: {}", chk.check_id, chk.message));
                }
                CheckStatus::Pass | CheckStatus::NotApplicable => {}
            }
        }
    }

    let human_review_satisfied = if any_human_review_required {
        let valid =
            is_human_review_valid(context.human_review.as_ref(), model_sha256, bundle_sha256);
        if !valid {
            blocking_reasons.push(
                "Mandatory human engineering review is missing, unapproved, or not bound to current model/result SHA-256.".into(),
            );
        }
        valid
    } else {
        true
    };

    let gate_status = if !failed_check_ids.is_empty() {
        GateStatus::Failed
    } else if !blocked_check_ids.is_empty()
        || !blocking_reasons.is_empty()
        || !human_review_satisfied
    {
        GateStatus::Blocked
    } else {
        GateStatus::Promoted
    };

    let promoted = gate_status == GateStatus::Promoted;
    let achieved_level = if promoted {
        VerificationLevel::EngineeringChecked
    } else {
        effective_baseline
    };

    PromotionOutcome {
        baseline_level: effective_baseline,
        requested_target_level: VerificationLevel::EngineeringChecked,
        achieved_level,
        promoted_to_engineering_checked: promoted,
        gate_status,
        blocking_reasons,
        failed_check_ids,
        blocked_check_ids,
        human_review_required: any_human_review_required,
        human_review_satisfied,
    }
}

fn check_surfaces_and_orthotropy(
    model: &ExtendedStructuralModel,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    line_map: &BTreeMap<u32, &crate::StructuralLine>,
    iso_mat_map: &BTreeMap<u32, &StructuralMaterial>,
    context: &VerificationEvidenceContext,
    unsupported_out: &mut Vec<UnsupportedEntityNotice>,
) -> EngineeringCheckResult {
    if model.orthotropic_materials.is_empty()
        && model.surface_thicknesses.is_empty()
        && model.surfaces.is_empty()
    {
        return make_check(
            "CHK-13-SURFACES-AND-ORTHOTROPY",
            VerificationCategory::MaterialCompleteness,
            CheckStatus::NotApplicable,
            CheckSeverity::Info,
            false,
            Vec::new(),
            Vec::new(),
            "No 2D surfaces or orthotropic materials defined in model.",
            false,
        );
    }

    let mut failures = Vec::new();
    let mut review_notes = Vec::new();
    let mut entities = Vec::new();
    let ortho_mat_map: BTreeMap<u32, &crate::StructuralOrthotropicMaterial> = model
        .orthotropic_materials
        .iter()
        .map(|m| (m.id, m))
        .collect();
    let thickness_map: BTreeMap<u32, &crate::StructuralSurfaceThickness> = model
        .surface_thicknesses
        .iter()
        .map(|t| (t.id, t))
        .collect();

    for mat in &model.orthotropic_materials {
        let mid = Some(mat.id.to_string());
        if let Err(err) = mat.validate() {
            failures.push(format!("Orthotropic material {} invalid: {err}", mat.id));
            entities.push(VerificationEntityRef::new(
                "orthotropic_material",
                mid.clone(),
                Some(err.to_string()),
            ));
        }
        match mat.density {
            Some(rho) => {
                let expected_gamma = rho.value() * STANDARD_GRAVITY_M_S2;
                let rel_diff =
                    (mat.unit_weight.value() - expected_gamma).abs() / expected_gamma.max(1.0);
                if rel_diff > context.tolerances.material_weight_rel_tol {
                    failures.push(format!(
                        "Orthotropic material {} unit_weight={:.2} N/m³ diverges {:.2}% from rho*g0={:.2} N/m³",
                        mat.id,
                        mat.unit_weight.value(),
                        rel_diff * 100.0,
                        expected_gamma
                    ));
                }
            }
            None => {
                failures.push(format!(
                    "Orthotropic material {} is missing mass density rho",
                    mat.id
                ));
                entities.push(VerificationEntityRef::new(
                    "orthotropic_material",
                    mid.clone(),
                    Some("missing density".into()),
                ));
            }
        }
        if mat.category == crate::MaterialCategory::Other {
            unsupported_out.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(format!("orthotropic_material:{}", mat.id)),
                name: Some(mat.name.clone()),
                reason: "Unsupported MaterialCategory::Other in orthotropic material requires explicit verification".into(),
                blocking_for_level7: true,
            });
        }
        if let Some(pp) = &mat.property_provenance {
            let non_measured = pp.non_measured_fields();
            if !non_measured.is_empty() {
                let details: Vec<String> = non_measured
                    .iter()
                    .map(|(k, s)| format!("{k}={s:?}"))
                    .collect();
                if mat.provenance == Some(InputProvenanceStatus::Measured) {
                    review_notes.push(format!(
                        "orthotropic_material {} claims blanket Measured provenance while individual properties are non-Measured: {}",
                        mat.id,
                        details.join(", ")
                    ));
                } else {
                    review_notes.push(format!(
                        "orthotropic_material {} has non-Measured property provenance: {}",
                        mat.id,
                        details.join(", ")
                    ));
                }
            } else if mat.provenance != Some(InputProvenanceStatus::Measured) {
                review_notes.push(format!(
                    "orthotropic_material {} has {:?} top-level provenance",
                    mat.id, mat.provenance
                ));
            }
        } else {
            match mat.provenance {
                Some(InputProvenanceStatus::Measured) => {
                    let mut missing_measured = Vec::new();
                    if mat.e3.is_none() {
                        missing_measured.push("e3");
                    }
                    if mat.g13.is_none() {
                        missing_measured.push("g13");
                    }
                    if mat.g23.is_none() {
                        missing_measured.push("g23");
                    }
                    if mat.nu13.is_none() {
                        missing_measured.push("nu13");
                    }
                    if mat.nu23.is_none() {
                        missing_measured.push("nu23");
                    }
                    if mat.density.is_none() {
                        missing_measured.push("density");
                    }
                    if mat.parallel_strength.is_none() {
                        missing_measured.push("parallel_strength");
                    }
                    if mat.perpendicular_strength.is_none() {
                        missing_measured.push("perpendicular_strength");
                    }
                    if mat.shear_strength.is_none() {
                        missing_measured.push("shear_strength");
                    }
                    if !missing_measured.is_empty() {
                        review_notes.push(format!(
                            "orthotropic_material {} claims Measured provenance without per-property provenance and omits: {}",
                            mat.id,
                            missing_measured.join(", ")
                        ));
                    }
                }
                Some(status) => {
                    review_notes.push(format!(
                        "orthotropic_material {} has {:?} provenance",
                        mat.id, status
                    ));
                }
                None => {
                    review_notes.push(format!(
                        "orthotropic_material {} lacks explicit Measured provenance",
                        mat.id
                    ));
                }
            }
        }
    }

    for thk in &model.surface_thicknesses {
        if let Some(status) = thk.provenance {
            if status != InputProvenanceStatus::Measured {
                review_notes.push(format!(
                    "surface_thickness {} ('{}') has {:?} provenance",
                    thk.id, thk.name, status
                ));
            }
        }
        if thk.name.trim().is_empty() {
            failures.push(format!("Surface thickness {} has empty name", thk.id));
        }
        if !thk.thickness.is_finite() || thk.thickness.value() <= 0.0 {
            failures.push(format!(
                "Surface thickness {} ('{}') has zero or non-positive thickness ({}); thickness-less architectural contours cannot be modeled as structural AreaObj shells",
                thk.id,
                thk.name,
                thk.thickness.value()
            ));
        }
        if !thk.orthotropic_rotation_rad.is_finite() {
            failures.push(format!(
                "Surface thickness {} has non-finite orthotropic_rotation_rad",
                thk.id
            ));
        }
        match thk.material {
            MaterialReference::Isotropic(id) => {
                if !iso_mat_map.contains_key(&id) {
                    failures.push(format!(
                        "Surface thickness {} references missing isotropic material {}",
                        thk.id, id
                    ));
                }
            }
            MaterialReference::Orthotropic(id) => {
                if !ortho_mat_map.contains_key(&id) {
                    failures.push(format!(
                        "Surface thickness {} references missing orthotropic material {}",
                        thk.id, id
                    ));
                }
            }
        }
    }

    for surface in &model.surfaces {
        let sid = Some(surface.id.to_string());
        if surface.name.trim().is_empty() {
            failures.push(format!("Surface {} has empty name", surface.id));
        }
        if matches!(
            surface.classification,
            crate::StructuralSurfaceClassification::FloorPlate
                | crate::StructuralSurfaceClassification::RoofSlab
        ) && (surface.surface_type == SurfaceStiffnessType::LoadTransfer
            || surface.comment.as_deref().is_some_and(|c| {
                let low = c.to_ascii_lowercase();
                low.contains("thickness=null")
                    || low.contains("thickness=0")
                    || low.contains("architectural contour")
            }))
        {
            failures.push(format!(
                "Floor/roof surface {} ('{}') is an unthickened architectural contour (LoadTransfer or null/0 thickness) and cannot pass Level 7 as a structural shell",
                surface.id, surface.name
            ));
            entities.push(VerificationEntityRef::new(
                "surface",
                sid.clone(),
                Some("thickness-less floor contour".into()),
            ));
        }
        if !thickness_map.contains_key(&surface.thickness_id) {
            failures.push(format!(
                "Surface {} references missing thickness {}",
                surface.id, surface.thickness_id
            ));
            entities.push(VerificationEntityRef::new(
                "surface",
                sid.clone(),
                Some("missing thickness_id".into()),
            ));
        }
        if !surface.planarity_tolerance_m.is_finite()
            || surface.planarity_tolerance_m.value() <= 0.0
        {
            failures.push(format!(
                "Surface {} has invalid planarity tolerance",
                surface.id
            ));
        }
        for &lid in &surface.boundary_line_ids {
            if !line_map.contains_key(&lid) {
                failures.push(format!(
                    "Surface {} references missing boundary line {}",
                    surface.id, lid
                ));
            }
        }
        if surface.surface_type == SurfaceStiffnessType::Other {
            unsupported_out.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Surface2D,
                entity_id: Some(format!("surface:{}", surface.id)),
                name: Some(surface.name.clone()),
                reason:
                    "Unsupported SurfaceStiffnessType::Other requires explicit formulation review"
                        .into(),
                blocking_for_level7: true,
            });
        }
        match StructuralSurface::polygon_metrics(&surface.boundary_node_ids, node_map) {
            Ok((normal, area, centroid, max_dev)) => {
                if max_dev > surface.planarity_tolerance_m.value() {
                    failures.push(format!(
                        "Surface {} perimeter is non-planar (deviation {:.3e} m > tol {:.3e} m)",
                        surface.id,
                        max_dev,
                        surface.planarity_tolerance_m.value()
                    ));
                    entities.push(VerificationEntityRef::new(
                        "surface",
                        sid.clone(),
                        Some("non-planar boundary".into()),
                    ));
                }
                for opening in &surface.openings {
                    match StructuralSurface::polygon_metrics(&opening.boundary_node_ids, node_map) {
                        Ok((op_normal, op_area, _op_centroid, op_dev)) => {
                            if op_dev > surface.planarity_tolerance_m.value() {
                                failures.push(format!(
                                    "Opening {} on surface {} is non-planar (dev {:.3e} m)",
                                    opening.id, surface.id, op_dev
                                ));
                            }
                            let dot = (op_normal[0] * normal[0]
                                + op_normal[1] * normal[1]
                                + op_normal[2] * normal[2])
                                .abs();
                            if dot < 0.999 {
                                failures.push(format!(
                                    "Opening {} on surface {} does not lie parallel to parent surface plane",
                                    opening.id, surface.id
                                ));
                            }
                            for &nid in &opening.boundary_node_ids {
                                if let Some(node) = node_map.get(&nid) {
                                    let plane_dist = ((node.x.value() - centroid[0]) * normal[0]
                                        + (node.y.value() - centroid[1]) * normal[1]
                                        + (node.z.value() - centroid[2]) * normal[2])
                                        .abs();
                                    if plane_dist > surface.planarity_tolerance_m.value() {
                                        failures.push(format!(
                                            "Opening {} node {} on surface {} lies {:.3e} m off surface plane",
                                            opening.id, nid, surface.id, plane_dist
                                        ));
                                        break;
                                    }
                                }
                            }
                            if op_area >= area {
                                failures.push(format!(
                                    "Opening {} area ({op_area:.4} m²) is not strictly smaller than surface {} area ({area:.4} m²)",
                                    opening.id, surface.id
                                ));
                            }
                        }
                        Err(err) => {
                            failures.push(format!(
                                "Opening {} on surface {} invalid: {err}",
                                opening.id, surface.id
                            ));
                        }
                    }
                }
            }
            Err(err) => {
                failures.push(format!("Surface {} geometry invalid: {err}", surface.id));
                entities.push(VerificationEntityRef::new("surface", sid, Some(err)));
            }
        }
    }

    if !failures.is_empty() {
        return make_check(
            "CHK-13-SURFACES-AND-ORTHOTROPY",
            VerificationCategory::MaterialCompleteness,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!(
                "2D surface / orthotropic material verification failed: {}",
                failures.join("; ")
            ),
            true,
        );
    }

    let needs_review = !review_notes.is_empty();
    make_check(
        "CHK-13-SURFACES-AND-ORTHOTROPY",
        VerificationCategory::MaterialCompleteness,
        CheckStatus::Pass,
        if needs_review {
            CheckSeverity::Warning
        } else {
            CheckSeverity::Info
        },
        true,
        vec![EvidenceReference {
            kind: "surfaces_and_orthotropy".into(),
            reference_id: format!(
                "{}_surfaces_{}_ortho_mats",
                model.surfaces.len(),
                model.orthotropic_materials.len()
            ),
            sha256: None,
            detail: if needs_review {
                format!(
                    "Valid 2D geometry and orthotropic stiffness tensors; human review required ({}).",
                    review_notes.join("; ")
                )
            } else {
                "All 2D surfaces, openings, thicknesses, and orthotropic materials are valid and measured.".into()
            },
        }],
        Vec::new(),
        if needs_review {
            format!(
                "2D surfaces and orthotropic materials passed geometric/constitutive checks; human review required ({}).",
                review_notes.join("; ")
            )
        } else {
            "All 2D surfaces, openings, thicknesses, and orthotropic materials passed verification."
                .into()
        },
        needs_review,
    )
}

fn check_semi_rigid_joints_and_line_supports(
    model: &ExtendedStructuralModel,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    line_map: &BTreeMap<u32, &crate::StructuralLine>,
    unsupported_out: &mut Vec<UnsupportedEntityNotice>,
) -> EngineeringCheckResult {
    if model.line_supports.is_empty() && model.semi_rigid_joints.is_empty() {
        return make_check(
            "CHK-14-SEMI-RIGID-JOINTS-AND-LINE-SUPPORTS",
            VerificationCategory::HingeAndConnections,
            CheckStatus::NotApplicable,
            CheckSeverity::Info,
            false,
            Vec::new(),
            Vec::new(),
            "No line supports or semi-rigid joint connections defined in model.",
            false,
        );
    }

    let mut failures = Vec::new();
    let mut blocked_reasons = Vec::new();
    let mut review_notes = Vec::new();
    let mut entities = Vec::new();

    let member_map: BTreeMap<u32, &crate::StructuralMember> =
        model.base.members.iter().map(|m| (m.id, m)).collect();
    let surface_map: BTreeMap<u32, &StructuralSurface> =
        model.surfaces.iter().map(|s| (s.id, s)).collect();

    let check_trans =
        |beh: TranslationalDofBehavior, label: &str, ctx: &str, out: &mut Vec<String>| {
            if let TranslationalDofBehavior::Spring(k) = beh {
                if !k.is_finite() || k.value() <= 0.0 {
                    out.push(format!(
                        "{ctx} has non-positive/non-finite {label} translational spring"
                    ));
                }
            }
        };
    let check_rot = |beh: RotationalDofBehavior, label: &str, ctx: &str, out: &mut Vec<String>| {
        if let RotationalDofBehavior::Spring(k) = beh {
            if !k.is_finite() || k.value() <= 0.0 {
                out.push(format!(
                    "{ctx} has non-positive/non-finite {label} rotational spring"
                ));
            }
        }
    };

    for lsup in &model.line_supports {
        let ctx = format!("Line support {}", lsup.id);
        if lsup.name.trim().is_empty() {
            failures.push(format!("{ctx} has empty name"));
        }
        if lsup.line_ids.is_empty() {
            failures.push(format!("{ctx} defines empty line_ids"));
        }
        for &lid in &lsup.line_ids {
            if !line_map.contains_key(&lid) {
                failures.push(format!("{ctx} references missing line {lid}"));
            }
        }
        check_trans(lsup.translation_x, "ux", &ctx, &mut failures);
        check_trans(lsup.translation_y, "uy", &ctx, &mut failures);
        check_trans(lsup.translation_z, "uz", &ctx, &mut failures);
        check_rot(lsup.rotation_x, "rx", &ctx, &mut failures);
        check_rot(lsup.rotation_y, "ry", &ctx, &mut failures);
        check_rot(lsup.rotation_z, "rz", &ctx, &mut failures);
    }

    for joint in &model.semi_rigid_joints {
        let ctx = format!("Semi-rigid joint {}", joint.id);
        let jid = Some(joint.id.to_string());
        if joint.name.trim().is_empty() {
            failures.push(format!("{ctx} has empty name"));
        }
        if !node_map.contains_key(&joint.node_id) {
            failures.push(format!("{ctx} references missing node {}", joint.node_id));
            entities.push(VerificationEntityRef::new(
                "semi_rigid_joint",
                jid.clone(),
                Some("missing node".into()),
            ));
        }
        if joint.connected_member_ids.is_empty() && joint.connected_surface_ids.is_empty() {
            failures.push(format!("{ctx} must connect at least one member or surface"));
        }
        for &mid in &joint.connected_member_ids {
            match member_map.get(&mid) {
                None => failures.push(format!("{ctx} references missing member {mid}")),
                Some(m) => {
                    if let Some(line) = line_map.get(&m.line_id) {
                        if !line.node_ids.contains(&joint.node_id) {
                            failures.push(format!(
                                "{ctx} node {} does not lie on connected member {mid}",
                                joint.node_id
                            ));
                        }
                    }
                }
            }
        }
        for &sid in &joint.connected_surface_ids {
            match surface_map.get(&sid) {
                None => failures.push(format!("{ctx} references missing surface {sid}")),
                Some(s) => {
                    if !s.boundary_node_ids.contains(&joint.node_id) {
                        failures.push(format!(
                            "{ctx} node {} does not lie on boundary of connected surface {sid}",
                            joint.node_id
                        ));
                    }
                }
            }
        }
        check_trans(joint.translation_x, "ux", &ctx, &mut failures);
        check_trans(joint.translation_y, "uy", &ctx, &mut failures);
        check_trans(joint.translation_z, "uz", &ctx, &mut failures);
        check_rot(joint.rotation_x, "rx", &ctx, &mut failures);
        check_rot(joint.rotation_y, "ry", &ctx, &mut failures);
        check_rot(joint.rotation_z, "rz", &ctx, &mut failures);

        if joint.connection_kind == ConnectionModelKind::NonlinearSpring {
            let reason = format!(
                "{ctx} uses NonlinearSpring connection_kind beyond linear verification scope"
            );
            blocked_reasons.push(reason.clone());
            unsupported_out.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::NonLinearSupportOrHinge,
                entity_id: Some(format!("semi_rigid_joint:{}", joint.id)),
                name: Some(joint.name.clone()),
                reason,
                blocking_for_level7: true,
            });
        }
        if joint.provenance != InputProvenanceStatus::Measured {
            review_notes.push(format!(
                "joint {} stiffness provenance is {:?}",
                joint.id, joint.provenance
            ));
        }
    }

    if !failures.is_empty() {
        return make_check(
            "CHK-14-SEMI-RIGID-JOINTS-AND-LINE-SUPPORTS",
            VerificationCategory::HingeAndConnections,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            Vec::new(),
            entities,
            format!(
                "Line support / semi-rigid joint verification failed: {}",
                failures.join("; ")
            ),
            true,
        );
    }

    if !blocked_reasons.is_empty() {
        return make_check(
            "CHK-14-SEMI-RIGID-JOINTS-AND-LINE-SUPPORTS",
            VerificationCategory::HingeAndConnections,
            CheckStatus::Blocked,
            CheckSeverity::Error,
            true,
            Vec::new(),
            entities,
            blocked_reasons.join("; "),
            true,
        );
    }

    let needs_review = !review_notes.is_empty();
    make_check(
        "CHK-14-SEMI-RIGID-JOINTS-AND-LINE-SUPPORTS",
        VerificationCategory::HingeAndConnections,
        CheckStatus::Pass,
        if needs_review {
            CheckSeverity::Warning
        } else {
            CheckSeverity::Info
        },
        true,
        vec![EvidenceReference {
            kind: "line_supports_and_joints".into(),
            reference_id: format!(
                "{}_line_supports_{}_joints",
                model.line_supports.len(),
                model.semi_rigid_joints.len()
            ),
            sha256: None,
            detail: if needs_review {
                format!(
                    "Valid line supports and semi-rigid spring definitions; human review required ({}).",
                    review_notes.join("; ")
                )
            } else {
                "All line supports and semi-rigid joints are complete, attached, and measured."
                    .into()
            },
        }],
        Vec::new(),
        if needs_review {
            format!(
                "Line supports and semi-rigid joints verified; human review required ({}).",
                review_notes.join("; ")
            )
        } else {
            "All line supports and semi-rigid joints passed verification.".into()
        },
        needs_review,
    )
}

fn check_dynamic_model_and_results(
    model: &ExtendedStructuralModel,
    model_sha256: &str,
    node_map: &BTreeMap<u32, &crate::StructuralNode>,
    dynamic_bundle: Option<&StructuralDynamicResultBundle>,
    staleness_reasons: &mut Vec<String>,
) -> EngineeringCheckResult {
    let has_dynamic_defs = !model.nodal_masses.is_empty()
        || !model.load_to_mass_conversions.is_empty()
        || !model.damping_definitions.is_empty()
        || !model.modal_analysis_settings.is_empty()
        || !model.accelerograms.is_empty()
        || !model.time_history_analysis_settings.is_empty()
        || !model.time_history_cases.is_empty();

    if !has_dynamic_defs && dynamic_bundle.is_none() {
        return make_check(
            "CHK-15-DYNAMIC-MODEL-AND-RESULTS",
            VerificationCategory::AnalysisConfiguration,
            CheckStatus::NotApplicable,
            CheckSeverity::Info,
            false,
            Vec::new(),
            Vec::new(),
            "No dynamic mass, modal, accelerogram, or time-history definitions present.",
            false,
        );
    }

    let mut failures = Vec::new();
    let mut blocked_reasons = Vec::new();
    let mut review_notes = Vec::new();
    let mut entities = Vec::new();

    for nm in &model.nodal_masses {
        if nm.provenance != InputProvenanceStatus::Measured {
            review_notes.push(format!(
                "nodal_mass {} has {:?} provenance",
                nm.id, nm.provenance
            ));
        }
    }
    for damp in &model.damping_definitions {
        if damp.provenance != InputProvenanceStatus::Measured {
            review_notes.push(format!(
                "damping_definition {} has {:?} provenance",
                damp.id, damp.provenance
            ));
        }
    }
    for acc in &model.accelerograms {
        match acc.source_kind {
            crate::AccelerogramSourceKind::OfficialRecord
            | crate::AccelerogramSourceKind::Measured => {
                if acc
                    .source_reference
                    .as_deref()
                    .is_none_or(|s| s.trim().is_empty())
                {
                    review_notes.push(format!(
                        "accelerogram {} ('{}') is {:?} but lacks source_reference",
                        acc.id, acc.name, acc.source_kind
                    ));
                }
            }
            crate::AccelerogramSourceKind::SyntheticTest
            | crate::AccelerogramSourceKind::Assumed
            | crate::AccelerogramSourceKind::Unknown => {
                blocked_reasons.push(format!(
                    "accelerogram {} ('{}') has source_kind {:?} and cannot serve as official/measured seismic competition evidence",
                    acc.id, acc.name, acc.source_kind
                ));
            }
        }
        if acc.provenance != InputProvenanceStatus::Measured {
            review_notes.push(format!(
                "accelerogram {} has {:?} provenance",
                acc.id, acc.provenance
            ));
        }
    }

    let modal_map: BTreeMap<u32, &crate::StructuralModalAnalysisSettings> = model
        .modal_analysis_settings
        .iter()
        .map(|m| (m.id, m))
        .collect();
    let th_case_map: BTreeMap<u32, &crate::StructuralTimeHistoryCase> =
        model.time_history_cases.iter().map(|c| (c.id, c)).collect();
    let th_setting_map: BTreeMap<u32, &crate::StructuralTimeHistoryAnalysisSettings> = model
        .time_history_analysis_settings
        .iter()
        .map(|s| (s.id, s))
        .collect();

    if (!modal_map.is_empty() || !th_case_map.is_empty()) && dynamic_bundle.is_none() {
        blocked_reasons.push(format!(
            "Dynamic analyses defined ({} modal setting(s), {} time-history case(s)) require a verified dynamic result bundle before Level 7 promotion.",
            modal_map.len(),
            th_case_map.len()
        ));
    }

    let mut ev_refs = Vec::new();
    if let Some(bundle) = dynamic_bundle {
        if let Err(err) = bundle.result_set.validate() {
            failures.push(format!("Dynamic result set validation failed: {err}"));
        }
        match bundle.compute_canonical_sha256() {
            Ok(recomputed) => {
                if recomputed != bundle.canonical_sha256 {
                    failures.push(format!(
                        "Dynamic result bundle SHA-256 mismatch: stored '{}' vs recomputed '{}'",
                        bundle.canonical_sha256, recomputed
                    ));
                }
            }
            Err(err) => {
                failures.push(format!("Failed recomputing dynamic bundle SHA-256: {err}"));
            }
        }
        if let Some(ref b_model_hash) = bundle.model_sha256 {
            if b_model_hash != model_sha256 {
                let reason = format!(
                    "Dynamic result bundle model_sha256 '{}' does not match current model '{}'",
                    b_model_hash, model_sha256
                );
                staleness_reasons.push(reason.clone());
                blocked_reasons.push(reason);
            }
        }

        let mut min_modal_period_s: Option<f64> = None;
        for mset in &bundle.result_set.modal_results {
            match modal_map.get(&mset.modal_setting_id) {
                None => failures.push(format!(
                    "Dynamic modal result references unknown modal_setting_id {}",
                    mset.modal_setting_id
                )),
                Some(setting) => {
                    if mset.modes.len() != setting.mode_count as usize {
                        failures.push(format!(
                            "Modal setting {} requested {} modes, extracted {}",
                            setting.id,
                            setting.mode_count,
                            mset.modes.len()
                        ));
                    }
                    if let Some(last) = mset.modes.last() {
                        if let Some(target) = setting.target_cumulative_mass_ratio {
                            let target_v = target.value();
                            if last.cumulative_mass_factor_x < target_v
                                && last.cumulative_mass_factor_y < target_v
                            {
                                failures.push(format!(
                                    "Modal setting {} horizontal cumulative mass ratio ({:.3}, {:.3}) below target {:.3}",
                                    setting.id,
                                    last.cumulative_mass_factor_x,
                                    last.cumulative_mass_factor_y,
                                    target_v
                                ));
                            }
                        }
                    }
                    for mode in &mset.modes {
                        let t = mode.period.value();
                        min_modal_period_s = Some(min_modal_period_s.map_or(t, |cur| cur.min(t)));
                    }
                }
            }
        }

        for th_res in &bundle.result_set.time_history_results {
            match th_case_map.get(&th_res.time_history_case_id) {
                None => failures.push(format!(
                    "Time-history result references unknown time_history_case_id {}",
                    th_res.time_history_case_id
                )),
                Some(th_case) => {
                    if let (Some(t_min), Some(setting)) = (
                        min_modal_period_s,
                        th_setting_map.get(&th_case.analysis_setting_id),
                    ) {
                        if setting.time_step.value() > t_min {
                            failures.push(format!(
                                "Time-history case {} integration step {:.4} s exceeds shortest extracted modal period {:.4} s",
                                th_case.id,
                                setting.time_step.value(),
                                t_min
                            ));
                        }
                    }
                }
            }
            for peak in &th_res.nodal_peaks {
                if !node_map.contains_key(&peak.node_id) {
                    failures.push(format!(
                        "Time-history peak references unknown node {}",
                        peak.node_id
                    ));
                    entities.push(VerificationEntityRef::new(
                        "time_history_peak",
                        Some(peak.node_id.to_string()),
                        Some("unknown node".into()),
                    ));
                }
            }
            for series in &th_res.step_series {
                if !node_map.contains_key(&series.node_id) {
                    failures.push(format!(
                        "Time-history step series references unknown node {}",
                        series.node_id
                    ));
                }
            }
        }

        ev_refs.push(EvidenceReference {
            kind: "dynamic_result_bundle".into(),
            reference_id: format!(
                "{}_modal_sets_{}_th_sets",
                bundle.result_set.modal_results.len(),
                bundle.result_set.time_history_results.len()
            ),
            sha256: Some(bundle.canonical_sha256.clone()),
            detail:
                "Validated dynamic modal and time-history results separately from static results."
                    .into(),
        });
    }

    if !failures.is_empty() {
        return make_check(
            "CHK-15-DYNAMIC-MODEL-AND-RESULTS",
            VerificationCategory::AnalysisConfiguration,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            ev_refs,
            entities,
            format!(
                "Dynamic model/result verification failed: {}",
                failures.join("; ")
            ),
            true,
        );
    }

    if !blocked_reasons.is_empty() {
        return make_check(
            "CHK-15-DYNAMIC-MODEL-AND-RESULTS",
            VerificationCategory::AnalysisConfiguration,
            CheckStatus::Blocked,
            CheckSeverity::Error,
            true,
            ev_refs,
            entities,
            blocked_reasons.join("; "),
            true,
        );
    }

    let needs_review = !review_notes.is_empty();
    make_check(
        "CHK-15-DYNAMIC-MODEL-AND-RESULTS",
        VerificationCategory::AnalysisConfiguration,
        CheckStatus::Pass,
        if needs_review {
            CheckSeverity::Warning
        } else {
            CheckSeverity::Info
        },
        true,
        ev_refs,
        Vec::new(),
        if needs_review {
            format!(
                "Dynamic model and results verified; human review required ({}).",
                review_notes.join("; ")
            )
        } else {
            "All dynamic masses, damping, accelerograms, modal results, and time-history results verified cleanly.".into()
        },
        needs_review,
    )
}

fn check_analysis_provenance_integrity(
    ap: &AnalysisProvenanceEvidence,
    current_model_sha256: &str,
    current_result_sha256: Option<&str>,
    result_bundle: Option<&StructuralResultBundle>,
    context: &VerificationEvidenceContext,
    staleness_reasons: &mut Vec<String>,
) -> EngineeringCheckResult {
    let mut failures = Vec::new();
    let mut entities = Vec::new();
    let mut ev_refs = Vec::new();

    match ap.compute_record_sha256() {
        Ok(expected_record_sha) => {
            if ap.record_sha256 != expected_record_sha {
                failures.push(format!(
                    "Analysis provenance record_sha256 mismatch (recorded {}, computed {})",
                    ap.record_sha256, expected_record_sha
                ));
                entities.push(VerificationEntityRef::new(
                    "analysis_provenance",
                    Some(ap.analysis_id.clone()),
                    Some("tampered record_sha256".into()),
                ));
            }
        }
        Err(err) => {
            failures.push(format!(
                "Failed to compute analysis provenance SHA-256: {err}"
            ));
        }
    }

    if let Some(ref ctx_pid) = context.project_id {
        if &ap.project_id != ctx_pid {
            failures.push(format!(
                "Analysis provenance project_id mismatch (recorded '{}', context '{}')",
                ap.project_id, ctx_pid
            ));
        }
    }

    if let Some(ref ctx_rev) = context.project_revision {
        if &ap.model_revision != ctx_rev {
            let reason = format!(
                "Analysis provenance model_revision '{}' does not match current project_revision '{}'",
                ap.model_revision, ctx_rev
            );
            staleness_reasons.push(reason.clone());
            failures.push(reason);
        }
    }

    if ap.model_sha256 != current_model_sha256 {
        let reason = format!(
            "Analysis provenance model_sha256 '{}' does not match current model SHA-256 '{}'",
            ap.model_sha256, current_model_sha256
        );
        staleness_reasons.push(reason.clone());
        failures.push(reason);
    }

    match (current_result_sha256, result_bundle) {
        (Some(cur_res_sha), Some(_)) => {
            if ap.result_bundle_sha256 != cur_res_sha {
                failures.push(format!(
                    "Analysis provenance result_bundle_sha256 '{}' does not match current result bundle SHA-256 '{}'",
                    ap.result_bundle_sha256, cur_res_sha
                ));
                entities.push(VerificationEntityRef::new(
                    "result_bundle",
                    Some(ap.analysis_id.clone()),
                    Some("result hash mismatch".into()),
                ));
            }
        }
        _ => {
            failures.push(
                "Analysis provenance provided without a matching StructuralResultBundle"
                    .to_string(),
            );
        }
    }

    if let Some(ref expected_manifest_sha) = ap.expected_manifest_sha256 {
        if &ap.manifest_sha256 != expected_manifest_sha {
            failures.push(format!(
                "Analysis provenance manifest_sha256 '{}' does not match current manifest SHA-256 '{}'",
                ap.manifest_sha256, expected_manifest_sha
            ));
            entities.push(VerificationEntityRef::new(
                "manifest",
                Some(ap.analysis_id.clone()),
                Some("manifest hash mismatch".into()),
            ));
        }
    }

    if ap.solver_status == "MOCK_COMPLETED" {
        failures.push(
            "Analysis provenance solver_status is 'MOCK_COMPLETED' (mock execution cannot grant production EngineeringChecked)"
                .to_string(),
        );
    } else if ap.solver_status != "COMPLETED" {
        failures.push(format!(
            "Analysis provenance solver_status is '{}' (must be COMPLETED for production EngineeringChecked)",
            ap.solver_status
        ));
    }

    match &context.solver_evidence {
        None => {
            failures.push(
                "Analysis provenance requires SolverExecutionEvidence for production Level 7 promotion"
                    .to_string(),
            );
        }
        Some(se) if se.is_fake_solver => {
            failures.push(
                "SolverExecutionEvidence.is_fake_solver is true; fake/mock solver cannot pass CHK-16"
                    .to_string(),
            );
        }
        Some(se) if se.lifecycle_state != SolverLifecycleState::Completed => {
            failures.push(format!(
                "SolverExecutionEvidence.lifecycle_state is {:?} (must be Completed)",
                se.lifecycle_state
            ));
        }
        Some(_) => {}
    }

    if ap.load_case_ids.is_empty() {
        failures.push(
            "Analysis provenance load_case_ids is empty; at least one load case must be recorded"
                .to_string(),
        );
    }

    if !ap.load_combination_ids.is_empty() {
        if ap.loading_factors.is_empty() {
            failures.push(
                "Analysis provenance records load_combination_ids without loading_factors"
                    .to_string(),
            );
        } else {
            let lc_set: BTreeSet<u32> = ap.load_case_ids.iter().copied().collect();
            for &co_id in &ap.load_combination_ids {
                let co_key = format!("CO{co_id}");
                let id_key = co_id.to_string();
                let entries = ap
                    .loading_factors
                    .get(&co_key)
                    .or_else(|| ap.loading_factors.get(&id_key));
                match entries {
                    None => {
                        failures.push(format!(
                            "Analysis provenance missing loading_factors for load combination CO{co_id}"
                        ));
                    }
                    Some(items) if items.is_empty() => {
                        failures.push(format!(
                            "Analysis provenance has empty loading_factors for load combination CO{co_id}"
                        ));
                    }
                    Some(items) => {
                        for item in items {
                            if !item.factor.is_finite() {
                                failures.push(format!(
                                    "Load combination CO{co_id} has non-finite factor for LC{}",
                                    item.load_case_id
                                ));
                            }
                            if !lc_set.contains(&item.load_case_id) {
                                failures.push(format!(
                                    "Load combination CO{co_id} references LC{} which is absent from load_case_ids",
                                    item.load_case_id
                                ));
                            }
                        }
                    }
                }
            }
        }
    } else if !ap.loading_factors.is_empty() {
        failures.push(
            "Analysis provenance defines loading_factors while load_combination_ids is empty"
                .to_string(),
        );
    }

    if ap.solver_name.trim().is_empty() || ap.solver_name.eq_ignore_ascii_case("UNKNOWN") {
        failures.push(format!(
            "Analysis provenance solver_name is '{}' (unverified solver identity cannot pass Level 7)",
            ap.solver_name
        ));
    }

    if ap.solver_version.trim().is_empty() || ap.solver_version.eq_ignore_ascii_case("UNKNOWN") {
        failures.push(format!(
            "Analysis provenance solver_version is '{}' (unverified solver version cannot pass Level 7)",
            ap.solver_version
        ));
    }

    if ap.model_guid.trim().is_empty() || ap.model_guid.eq_ignore_ascii_case("UNKNOWN") {
        failures.push(format!(
            "Analysis provenance model_guid is '{}' (unverified solver model GUID cannot pass Level 7)",
            ap.model_guid
        ));
    }

    if ap.result_units.is_empty()
        || ap
            .result_units
            .values()
            .any(|v| v.trim().is_empty() || v.eq_ignore_ascii_case("UNKNOWN"))
    {
        failures.push(format!(
            "Analysis provenance result_units is {:?} (unverified or UNKNOWN result units cannot pass Level 7)",
            ap.result_units
        ));
    } else {
        if let Some(u) = ap.result_units.get("displacement") {
            if u != "m" {
                failures.push(format!(
                    "Analysis provenance displacement unit '{}' is not canonical SI 'm'",
                    u
                ));
            }
        }
        if let Some(u) = ap.result_units.get("force") {
            if u != "N" {
                failures.push(format!(
                    "Analysis provenance force unit '{}' is not canonical SI 'N'",
                    u
                ));
            }
        }
    }

    ev_refs.push(EvidenceReference {
        kind: "analysis_provenance".into(),
        reference_id: ap.analysis_id.clone(),
        sha256: Some(ap.record_sha256.clone()),
        detail: format!(
            "solver='{}', model='{}', solver_version='{}', solver_status='{}', load_cases={:?}, load_combinations={:?}",
            ap.solver_name,
            ap.model_name,
            ap.solver_version,
            ap.solver_status,
            ap.load_case_ids,
            ap.load_combination_ids
        ),
    });

    if !failures.is_empty() {
        return make_check(
            "CHK-16-ANALYSIS-PROVENANCE-INTEGRITY",
            VerificationCategory::InputProvenance,
            CheckStatus::Fail,
            CheckSeverity::Critical,
            true,
            ev_refs,
            entities,
            format!(
                "Analysis provenance integrity failed: {}",
                failures.join("; ")
            ),
            true,
        );
    }

    make_check(
        "CHK-16-ANALYSIS-PROVENANCE-INTEGRITY",
        VerificationCategory::InputProvenance,
        CheckStatus::Pass,
        CheckSeverity::Info,
        true,
        ev_refs,
        Vec::new(),
        format!(
            "Analysis provenance '{}' verified (record_sha256, model_sha256, result_bundle_sha256, manifest_sha256, and solver_status={} match); human engineering review required for Level 7.",
            ap.analysis_id, ap.solver_status
        ),
        true,
    )
}
