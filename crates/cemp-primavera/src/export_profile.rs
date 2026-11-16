//! Version profiles, capabilities matrix, certification states, diagnostics,
//! ID mapping manifests, and deterministic export manifests for M7.6 Primavera
//! P6 XER and PMXML exporters.

use cemp_schedule::{ExportEligibilityReport, TimestampUtc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Schema version for [`PrimaveraExportManifest`].
pub const PRIMAVERA_EXPORT_MANIFEST_SCHEMA_VERSION: &str = "cemp.primavera.export_manifest.v1";

/// Schema version for [`PrimaveraExportValidationReport`].
pub const PRIMAVERA_EXPORT_VALIDATION_SCHEMA_VERSION: &str = "cemp.primavera.export_validation.v1";

/// Supported target export exchange format.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PrimaveraExportFormat {
    /// Primavera P6 tab-delimited exchange format (`.xer`).
    Xer,
    /// Native Oracle Primavera P6 XML (`APIBusinessObjects`, `.xml` / PMXML — NOT MS Project XML).
    Pmxml,
}

/// Explicit target Primavera P6 version profile.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PrimaveraExportVersion {
    /// Primavera P6 v20.12
    P6R20_12,
    /// Primavera P6 v21.12
    P6R21_12,
    /// Primavera P6 v22.12
    P6R22_12,
    /// Primavera P6 v23.12
    P6R23_12,
    /// Primavera P6 v24.12
    P6R24_12,
    /// Primavera P6 v25.12
    P6R25_12,
    /// Explicit unsupported/unknown version token so callers fail closed rather than
    /// silently falling back to a different version.
    Unsupported(String),
}

impl PrimaveraExportVersion {
    /// Returns the exact version token expected in `ERMHDR` for `.xer` exports.
    pub fn xer_header_version(&self) -> Option<&'static str> {
        match self {
            Self::P6R20_12 => Some("20.12"),
            Self::P6R21_12 => Some("21.12"),
            Self::P6R22_12 => Some("22.12"),
            Self::P6R23_12 => Some("23.12"),
            Self::P6R24_12 => Some("24.12"),
            Self::P6R25_12 => Some("25.12"),
            Self::Unsupported(_) => None,
        }
    }

    /// Parses a P6 version string strictly; unrecognized strings map to [`Self::Unsupported`].
    pub fn parse_strict(raw: &str) -> Self {
        match raw.trim() {
            "20.12" | "20" => Self::P6R20_12,
            "21.12" | "21" => Self::P6R21_12,
            "22.12" | "22" => Self::P6R22_12,
            "23.12" | "23" => Self::P6R23_12,
            "24.12" | "24" => Self::P6R24_12,
            "25.12" | "25" => Self::P6R25_12,
            other => Self::Unsupported(other.to_string()),
        }
    }

    /// Returns the PMXML API namespace corresponding to supported versions.
    pub fn pmxml_namespace(&self) -> Option<&'static str> {
        match self {
            Self::P6R20_12 => {
                Some("http://xmlns.oracle.com/Primavera/P6/V20.12/API/BusinessObjects")
            }
            Self::P6R21_12 => {
                Some("http://xmlns.oracle.com/Primavera/P6/V21.12/API/BusinessObjects")
            }
            Self::P6R22_12 => {
                Some("http://xmlns.oracle.com/Primavera/P6/V22.12/API/BusinessObjects")
            }
            Self::P6R23_12 => {
                Some("http://xmlns.oracle.com/Primavera/P6/V23.12/API/BusinessObjects")
            }
            Self::P6R24_12 => {
                Some("http://xmlns.oracle.com/Primavera/P6/V24.12/API/BusinessObjects")
            }
            Self::P6R25_12 => {
                Some("http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects")
            }
            Self::Unsupported(_) => None,
        }
    }
}

/// Export mode controlling strict blocking vs diagnostic preview output.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PrimaveraExportMode {
    /// Fail closed on any invalid model, missing/stale approval, missing/mismatched
    /// template or schema, unsupported lossy field, or unverified compatibility gate.
    #[default]
    Strict,
    /// Produce a diagnostic preview artifact while surfacing every blocking issue,
    /// missing field, and unsupported mapping explicitly. Never certified `ImportReady`.
    Preview,
}

/// Governs how strict mode treats unverified native P6 template/XSD/checksum evidence.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityGatePolicy {
    /// Default for production rigor: refuse `ImportReady` strict export when genuine P6
    /// template/XSD or P6 checksum verification is not established offline.
    #[default]
    RequireVerifiedNativeCompatibility,
    /// Allows strict domain/approval/FK/round-trip verification against a synthetic XER
    /// template or PMXML version profile, tagging output strictly as
    /// [`ExportArtifactCertification::StructurallyVerifiedSyntheticOnly`].
    AllowSyntheticProfileOnly,
}

/// Controls M7.4 Human Review enforcement relative to source provenance.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExportAuthorizationPolicy {
    /// Requires valid non-stale M7.4 [`cemp_schedule::HumanReviewRecord`] whenever PDF
    /// extraction provenance, an extraction batch, or a review record is present; allows
    /// directly constructed/trusted non-PDF models after strict validation + revision hash check.
    #[default]
    SourceAware,
    /// Unconditionally requires an approving M7.4 `HumanReviewRecord` bound to exact
    /// canonical model hash and revision regardless of model origin.
    RequireHumanReview,
}

/// Explicit version-scoped Primavera export capability matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraExportCapabilities {
    pub format: PrimaveraExportFormat,
    pub version: PrimaveraExportVersion,
    pub is_supported: bool,
    pub requires_template: bool,
    pub supports_xsd_schema: bool,
    pub supported_features: Vec<String>,
    pub supported_dependency_types: Vec<String>,
    pub supported_resource_and_cost_fields: Vec<String>,
    pub unsupported_features: Vec<String>,
    pub checksum_policy_note: String,
    pub compatibility_restrictions: Vec<String>,
}

impl PrimaveraExportCapabilities {
    /// Returns the deterministic capability matrix entry for `(format, version)`.
    pub fn for_version(format: PrimaveraExportFormat, version: PrimaveraExportVersion) -> Self {
        if matches!(version, PrimaveraExportVersion::Unsupported(_)) {
            return Self {
                format,
                version,
                is_supported: false,
                requires_template: format == PrimaveraExportFormat::Xer,
                supports_xsd_schema: format == PrimaveraExportFormat::Pmxml,
                supported_features: Vec::new(),
                supported_dependency_types: Vec::new(),
                supported_resource_and_cost_fields: Vec::new(),
                unsupported_features: vec![
                    "All features unsupported for unknown P6 version".to_string()
                ],
                checksum_policy_note: "Target P6 version is unsupported.".to_string(),
                compatibility_restrictions: vec![
                    "Silently falling back to another P6 version is prohibited.".to_string(),
                ],
            };
        }

        let common_deps = vec![
            "FS".to_string(),
            "SS".to_string(),
            "FF".to_string(),
            "SF".to_string(),
        ];

        match format {
            PrimaveraExportFormat::Xer => Self {
                format,
                version,
                is_supported: true,
                requires_template: true,
                supports_xsd_schema: false,
                supported_features: vec![
                    "PROJECT_SINGLE_EXPORT".to_string(),
                    "PROJWBS_HIERARCHY".to_string(),
                    "COST_ACCOUNT_HIERARCHY_ACCOUNT".to_string(),
                    "TASK_CORE_AND_CONSTRAINTS".to_string(),
                    "CALENDAR_SEXP_WEEK_AND_EXCEPTIONS".to_string(),
                    "RSRC_RSRCRATE_AND_TASKRSRC".to_string(),
                    "CURRTYPE_AND_UMEASURE".to_string(),
                    "ACTIVITY_CODES_ACTVTYPE_ACTVCODE_TASKACTV".to_string(),
                    "USER_DEFINED_FIELDS_UDFTYPE_UDFVALUE".to_string(),
                    "BASELINE_LINKED_PROJECT_AND_SNAPSHOT".to_string(),
                ],
                supported_dependency_types: common_deps,
                supported_resource_and_cost_fields: vec![
                    "ACCOUNT.acct_short_name".to_string(),
                    "ACCOUNT.parent_acct_id".to_string(),
                    "RSRC.rsrc_short_name".to_string(),
                    "RSRC.rsrc_type".to_string(),
                    "RSRCRATE.cost_per_qty".to_string(),
                    "TASK.acct_id".to_string(),
                    "TASKRSRC.acct_id".to_string(),
                    "TASKRSRC.target_qty".to_string(),
                    "TASKRSRC.act_reg_qty".to_string(),
                    "TASKRSRC.remain_qty".to_string(),
                    "TASKRSRC.target_cost".to_string(),
                    "TASKRSRC.act_reg_cost".to_string(),
                    "TASKRSRC.remain_cost".to_string(),
                ],
                unsupported_features: vec![
                    "PER_LINK_LAG_CALENDAR_24H_OR_EXPLICIT".to_string(),
                    "STANDALONE_ACTIVITY_DIRECT_CONTROL_COST_WITHOUT_TASKRSRC".to_string(),
                    "BASELINE_FULL_EARNED_VALUE_PERIOD_SPREADS_AND_MULTI_SCENARIO_DIFFS"
                        .to_string(),
                    "FX_CONVERSION_HISTORY".to_string(),
                    "MULTI_CONSTRAINT_CUSTOM_CALENDAR_EXCEPTIONS_RECURRING".to_string(),
                ],
                checksum_policy_note: "Proprietary P6 XER checksum algorithm is NOT established offline; synthetic exports set ChecksumStatus::NotGeneratedUnverified."
                    .to_string(),
                compatibility_restrictions: vec![
                    "Genuine Oracle Primavera P6 template not present in repository; offline verification uses synthetic templates only."
                        .to_string(),
                ],
            },
            PrimaveraExportFormat::Pmxml => Self {
                format,
                version,
                is_supported: true,
                requires_template: false,
                supports_xsd_schema: true,
                supported_features: vec![
                    "APIBusinessObjects_ROOT".to_string(),
                    "CURRENCY_AND_PROJECT".to_string(),
                    "WBS_HIERARCHY".to_string(),
                    "COST_ACCOUNT_HIERARCHY".to_string(),
                    "ACTIVITY_AND_PRIMARY_SECONDARY_CONSTRAINTS".to_string(),
                    "CALENDAR_STANDARD_WEEK_AND_EXCEPTIONS".to_string(),
                    "RESOURCE_AND_RESOURCE_ASSIGNMENT".to_string(),
                    "RELATIONSHIP_LAG_AND_DATES".to_string(),
                    "ACTIVITY_CODE_TYPES_CODES_AND_ASSIGNMENTS".to_string(),
                    "UDF_TYPES_AND_ENTITY_VALUES".to_string(),
                    "BASELINE_PROJECT_AND_ACTIVITY_SNAPSHOTS".to_string(),
                ],
                supported_dependency_types: common_deps,
                supported_resource_and_cost_fields: vec![
                    "CostAccount.Id".to_string(),
                    "CostAccount.ParentObjectId".to_string(),
                    "Activity.CostAccountObjectId".to_string(),
                    "Resource.Id".to_string(),
                    "Resource.Type".to_string(),
                    "Resource.PricePerUnit".to_string(),
                    "ResourceAssignment.CostAccountObjectId".to_string(),
                    "ResourceAssignment.PlannedUnits".to_string(),
                    "ResourceAssignment.ActualUnits".to_string(),
                    "ResourceAssignment.RemainingUnits".to_string(),
                    "ResourceAssignment.PlannedCost".to_string(),
                    "ResourceAssignment.ActualCost".to_string(),
                    "ResourceAssignment.RemainingCost".to_string(),
                ],
                unsupported_features: vec![
                    "PER_LINK_LAG_CALENDAR_24H_OR_EXPLICIT".to_string(),
                    "STANDALONE_ACTIVITY_DIRECT_CONTROL_COST_WITHOUT_RESOURCE_ASSIGNMENT"
                        .to_string(),
                    "BASELINE_FULL_EARNED_VALUE_PERIOD_SPREADS_AND_MULTI_SCENARIO_DIFFS"
                        .to_string(),
                    "AUTHORITATIVE_ORACLE_XSD_NOT_BUNDLED".to_string(),
                ],
                checksum_policy_note: "Native P6 PMXML checksum/signature behavior is marked NotGeneratedUnverified without an authoritative P6 fixture."
                    .to_string(),
                compatibility_restrictions: vec![
                    "Oracle P6 official XSD schema is not present in repository; offline validation verifies XML well-formedness, profile hierarchy, and foreign keys."
                        .to_string(),
                ],
            },
        }
    }
}

/// Explicit Primavera checksum verification state on exported files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum P6ChecksumStatus {
    /// Checksum algorithm verified against genuine P6 fixtures and appended/embedded.
    Verified { algorithm: String, digest: String },
    /// Proprietary P6 checksum algorithm is not established for this environment; not fabricated.
    NotGeneratedUnverified { reason: String },
    /// Checksum validation failed.
    Failed { reason: String },
}

/// Certification status separating real import readiness from synthetic/preview artifacts.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExportArtifactCertification {
    /// Strict export backed by verified genuine P6 template / XSD + verified P6 checksum + full M7.4 eligibility.
    ImportReady,
    /// Strict structural, ID, approval, mapping, and round-trip checks passed against a synthetic profile/template;
    /// MUST NOT be marketed as genuine P6 import-verified without M7.8 live test.
    StructurallyVerifiedSyntheticOnly,
    /// Diagnostic preview generated despite blocking or lossy conditions; never import-ready.
    PreviewDiagnosticOnly,
    /// Blocked; export artifact refused.
    Blocked,
}

/// Severity of an export diagnostic.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExportDiagnosticSeverity {
    Info,
    Warning,
    Error,
    Blocking,
}

/// Structured diagnostic emitted during export authorization, mapping, serialization, or validation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraExportDiagnostic {
    pub severity: ExportDiagnosticSeverity,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

/// Origin of a mapped Primavera internal numeric ID.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum IdAllocationOrigin {
    /// Original P6 numeric ID preserved cleanly after verifying zero collision.
    PreservedOriginalP6,
    /// Deterministically allocated sequential numeric ID avoiding all template & table collisions.
    AllocatedDeterministic,
}

/// Single traceable link between a CEMP canonical ID and its exported Primavera numeric ID.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportIdMappingEntry {
    pub entity_type: String,
    pub cemp_id: String,
    pub p6_internal_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_p6_id: Option<String>,
    pub origin: IdAllocationOrigin,
    pub reason: String,
}

/// Deterministic export ID mapping manifest.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportIdMappingManifest {
    pub entries: Vec<ExportIdMappingEntry>,
}

/// Explicit classification of how each feature/entity fares during format conversion or round-trip.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonEquivalence {
    ExactPreserved,
    NormalizedRepresentation,
    VersionTransformed,
    UnsupportedDroppedOrBlocked,
    PreviewOmitted,
}

/// Explicit feature/field loss or transformation observation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeatureLossRecord {
    pub entity_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    pub field: String,
    pub equivalence: ComparisonEquivalence,
    pub detail: String,
}

/// Entity count summary for exported Primavera artifacts.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraExportEntityCounts {
    pub project_count: usize,
    pub wbs_count: usize,
    pub calendar_count: usize,
    pub activity_count: usize,
    pub dependency_count: usize,
    pub constraint_count: usize,
    pub resource_count: usize,
    pub resource_assignment_count: usize,
    pub currency_count: usize,
    #[serde(default)]
    pub cost_account_count: usize,
    #[serde(default)]
    pub activity_code_type_count: usize,
    #[serde(default)]
    pub activity_code_value_count: usize,
    #[serde(default)]
    pub activity_code_assignment_count: usize,
    #[serde(default)]
    pub udf_type_count: usize,
    #[serde(default)]
    pub udf_value_count: usize,
    #[serde(default)]
    pub baseline_activity_count: usize,
}

/// Post-serialization structural & round-trip validation report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraExportValidationReport {
    pub schema_version: String,
    pub format: PrimaveraExportFormat,
    pub target_version: PrimaveraExportVersion,
    pub certification: ExportArtifactCertification,
    pub syntax_well_formed: bool,
    pub foreign_keys_verified: bool,
    pub xsd_schema_validated: bool,
    pub xer_round_trip_audited: bool,
    pub pmxml_profile_validated: bool,
    pub is_valid: bool,
    pub entity_counts: PrimaveraExportEntityCounts,
    pub diagnostics: Vec<PrimaveraExportDiagnostic>,
    pub feature_notes: Vec<FeatureLossRecord>,
}

/// Runtime-variable execution metadata intentionally kept separate from deterministic `content_sha256`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportExecutionMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported_at: Option<TimestampUtc>,
}

/// Complete deterministic export manifest (`cemp.primavera.export_manifest.v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraExportManifest {
    pub schema_version: String,
    pub exporter_crate_version: String,
    pub format: PrimaveraExportFormat,
    pub target_version: PrimaveraExportVersion,
    pub mode: PrimaveraExportMode,
    pub certification: ExportArtifactCertification,
    pub source_model_sha256: String,
    pub source_schedule_revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_cemp_project_id: Option<String>,
    pub source_document_hashes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_review_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_review_sha256: Option<String>,
    pub review_eligibility: ExportEligibilityReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_origin: Option<String>,
    pub output_sha256: String,
    pub output_byte_len: usize,
    pub checksum_status: P6ChecksumStatus,
    pub entity_counts: PrimaveraExportEntityCounts,
    pub id_mapping: ExportIdMappingManifest,
    pub capabilities: PrimaveraExportCapabilities,
    pub feature_notes: Vec<FeatureLossRecord>,
    pub diagnostics: Vec<PrimaveraExportDiagnostic>,
    /// Deterministic SHA-256 over canonical manifest content excluding runtime `execution`.
    pub deterministic_manifest_sha256: String,
    /// Runtime metadata (e.g. `exported_at`) kept outside `deterministic_manifest_sha256`.
    pub execution: ExportExecutionMetadata,
}

impl PrimaveraExportManifest {
    /// Computes canonical SHA-256 excluding `deterministic_manifest_sha256` and `execution`.
    pub fn compute_deterministic_hash(&self) -> Result<String, serde_json::Error> {
        let mut copy = self.clone();
        copy.deterministic_manifest_sha256.clear();
        copy.execution = ExportExecutionMetadata::default();
        let canonical = serde_json::to_vec(&copy)?;
        Ok(hex::encode(Sha256::digest(&canonical)))
    }
}

/// Complete verified export output containing serialized bytes, manifest, and validation report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrimaveraExportResult {
    pub bytes: Vec<u8>,
    pub text_utf8: String,
    pub manifest: PrimaveraExportManifest,
    pub validation_report: PrimaveraExportValidationReport,
}
