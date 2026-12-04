//! `SAP-H0` — Scope inventory, registry pinning, capability matrix, and replayable fixture catalog.
//!
//! Pins the audited community reference registries (`Skills_SAP` and `SAP2000_MCP`),
//! separates contract-only vs live-validated vs independently numerically checked
//! capabilities, and prevents registry flags or missing evidence from claiming live support.

use crate::Sap2000UnitPreset;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Schema version for [`Sap2000CapabilityMatrix`].
pub const SAP2000_CAPABILITY_MATRIX_SCHEMA_VERSION: &str = "cemp.sap2000.capability_matrix.v1";

/// Schema version for [`Sap2000FixtureCatalog`].
pub const SAP2000_FIXTURE_CATALOG_SCHEMA_VERSION: &str = "cemp.sap2000.fixture_catalog.v1";

/// Audited Git blob SHA for `fcocarrascob/Skills_SAP` `scripts/registry.json`.
pub const SKILLS_SAP_REGISTRY_BLOB: &str = "73591b6f46e690658425ea7cd14051abba4fc8d1";

/// Audited Git blob SHA for `nhantruong96/SAP2000_MCP` `scripts/registry.json`.
pub const SAP2000_MCP_REGISTRY_BLOB: &str = "6d21aab1292fc1751f5e5abedb5bcd9495a766ca";

/// Reference counts established in the SAP-H0 audit baseline.
pub const SKILLS_SAP_PATH_COUNT: usize = 352;
pub const SAP2000_MCP_PATH_COUNT: usize = 275;
pub const COMBINED_DISTINCT_PATH_COUNT: usize = 385;
pub const DLL_RESOLVED_COUNT: usize = 334;
pub const DLL_UNRESOLVED_CANDIDATE_COUNT: usize = 18;
pub const SUPPLEMENTAL_PATH_COUNT: usize = 33;

/// Audited target SAP2000 build and OAPI interface versions.
pub const AUDITED_SAP2000_BUILD: &str = "26.2.0.3006";
pub const AUDITED_SAP2000_DLL_VERSION: &str = "SAP2000v1.dll 2.6.0.0";
pub const AUDITED_OAPI_VERSION: &str = "2.006";

/// High-level engineering MCP operation classes tracked by the SAP2000 capability matrix.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000CapabilityOperation {
    Discover,
    Read,
    Preview,
    Apply,
    Run,
    Extract,
    Verify,
}

/// Ordered verification level established for a capability cell.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000EvidenceLevel {
    Unverified,
    ContractOnly,
    LiveHostValidated,
    IndependentlyNumericallyChecked,
}

/// CSI SAP2000 license tier required for an operation.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000LicenseTier {
    Basic,
    Plus,
    Advanced,
    Ultimate,
}

/// Runtime ownership mode enforced when executing an operation.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000SessionOwnershipMode {
    OwnedIsolated,
    AttachedReadOnly,
}

/// Disposition recorded for an audited reference OAPI path.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000ReferenceDisposition {
    CoveredByCempTool,
    PlannedInHardening,
    UnresolvedNamingCandidate,
    UnsupportedOrOperatorPath,
}

/// Summary of pinned community reference registries and DLL reflection checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000RegistryPinSummary {
    pub skills_sap_blob: String,
    pub sap2000_mcp_blob: String,
    pub skills_sap_path_count: usize,
    pub sap2000_mcp_path_count: usize,
    pub combined_distinct_path_count: usize,
    pub dll_resolved_count: usize,
    pub dll_unresolved_candidate_count: usize,
    pub supplemental_path_count: usize,
    pub target_build: String,
    pub oapi_dll_version: String,
    pub historical_oapi_version: String,
}

/// Reviewed disposition for a reference OAPI member path or supplemental candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ReferencePathEntry {
    pub raw_path: String,
    pub registry_source: String,
    pub dll_signature_resolved: bool,
    pub equivalent_cemp_operation: String,
    pub disposition: Sap2000ReferenceDisposition,
    pub target_phase: String,
    pub reason_code: String,
}

/// Single capability matrix cell indexed by feature family, operation, build, and ownership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000CapabilityCell {
    pub cell_id: String,
    pub feature_family: String,
    pub operation: Sap2000CapabilityOperation,
    pub target_build: String,
    pub oapi_version: String,
    pub min_license_tier: Sap2000LicenseTier,
    pub session_ownership: Sap2000SessionOwnershipMode,
    pub api_or_operator_route: String,
    pub cemp_tool: Option<String>,
    pub evidence_level: Sap2000EvidenceLevel,
    /// Marks entries sourced only from an external registry flag; cannot claim live support.
    pub registry_claimed_only: bool,
    pub evidence_ids: Vec<String>,
    pub reason_code: String,
    pub limitations: Vec<String>,
}

/// Aggregate summary counts computed from [`Sap2000CapabilityMatrix`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000CapabilitySummary {
    pub total_cells: usize,
    pub unverified_cells: usize,
    pub contract_only_cells: usize,
    pub live_host_validated_cells: usize,
    pub independently_checked_cells: usize,
    pub total_tracked_reference_paths: usize,
    pub unresolved_candidate_paths: usize,
}

/// Machine-readable SAP2000 capability and evidence matrix (`SAP-H0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000CapabilityMatrix {
    pub schema_version: String,
    pub registry_pin: Sap2000RegistryPinSummary,
    pub cells: Vec<Sap2000CapabilityCell>,
    pub reference_paths: Vec<Sap2000ReferencePathEntry>,
}

impl Sap2000CapabilityMatrix {
    /// Validates internal invariants so missing evidence or registry flags never inflate claims.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != SAP2000_CAPABILITY_MATRIX_SCHEMA_VERSION {
            return Err(format!(
                "Unexpected schema_version '{}', expected '{}'",
                self.schema_version, SAP2000_CAPABILITY_MATRIX_SCHEMA_VERSION
            ));
        }
        if self.registry_pin.skills_sap_blob != SKILLS_SAP_REGISTRY_BLOB {
            return Err("Pinned Skills_SAP registry blob mismatch".to_string());
        }
        if self.registry_pin.sap2000_mcp_blob != SAP2000_MCP_REGISTRY_BLOB {
            return Err("Pinned SAP2000_MCP registry blob mismatch".to_string());
        }
        if self.registry_pin.dll_resolved_count
            + self.registry_pin.dll_unresolved_candidate_count
            + self.registry_pin.supplemental_path_count
            != self.registry_pin.combined_distinct_path_count
        {
            return Err("Registry path partition counts do not sum to 385".to_string());
        }

        for cell in &self.cells {
            if cell.cell_id.trim().is_empty() || cell.reason_code.trim().is_empty() {
                return Err(format!(
                    "Capability cell '{}' has empty cell_id or reason_code",
                    cell.cell_id
                ));
            }
            if cell.registry_claimed_only
                && cell.evidence_level >= Sap2000EvidenceLevel::LiveHostValidated
            {
                return Err(format!(
                    "Cell '{}' cannot claim {:?} from a community registry flag alone",
                    cell.cell_id, cell.evidence_level
                ));
            }
            if cell.evidence_level >= Sap2000EvidenceLevel::LiveHostValidated {
                if cell.evidence_ids.is_empty()
                    || cell.evidence_ids.iter().any(|id| id.trim().is_empty())
                {
                    return Err(format!(
                        "Live-validated cell '{}' must cite at least one non-empty evidence_id",
                        cell.cell_id
                    ));
                }
                if cell.api_or_operator_route.trim().is_empty() {
                    return Err(format!(
                        "Live-validated cell '{}' must record api_or_operator_route",
                        cell.cell_id
                    ));
                }
            }
        }

        for entry in &self.reference_paths {
            if entry.raw_path.trim().is_empty() || entry.reason_code.trim().is_empty() {
                return Err(format!(
                    "Reference path '{}' must have non-empty raw_path and reason_code",
                    entry.raw_path
                ));
            }
            if !entry.dll_signature_resolved
                && entry.disposition == Sap2000ReferenceDisposition::CoveredByCempTool
            {
                return Err(format!(
                    "Unresolved DLL signature '{}' cannot be marked CoveredByCempTool without resolution",
                    entry.raw_path
                ));
            }
        }

        Ok(())
    }

    /// Computes summary metrics across all capability cells and tracked reference paths.
    pub fn summary(&self) -> Sap2000CapabilitySummary {
        let mut unverified = 0;
        let mut contract_only = 0;
        let mut live_host = 0;
        let mut independent = 0;
        for cell in &self.cells {
            match cell.evidence_level {
                Sap2000EvidenceLevel::Unverified => unverified += 1,
                Sap2000EvidenceLevel::ContractOnly => contract_only += 1,
                Sap2000EvidenceLevel::LiveHostValidated => live_host += 1,
                Sap2000EvidenceLevel::IndependentlyNumericallyChecked => independent += 1,
            }
        }
        let unresolved = self
            .reference_paths
            .iter()
            .filter(|r| !r.dll_signature_resolved)
            .count();

        Sap2000CapabilitySummary {
            total_cells: self.cells.len(),
            unverified_cells: unverified,
            contract_only_cells: contract_only,
            live_host_validated_cells: live_host,
            independently_checked_cells: independent,
            total_tracked_reference_paths: self.reference_paths.len(),
            unresolved_candidate_paths: unresolved,
        }
    }
}

/// Origin category for replayable SAP-H0 verification fixtures.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000FixtureOrigin {
    GeneratedAnalytical,
    CsiRepresentativeExample,
    SanitizedNativeCopy,
}

/// Expected quantity and tolerance bound for fixture verification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000FixtureTolerance {
    pub quantity_name: String,
    pub unit: String,
    pub expected_value: f64,
    pub abs_tol: f64,
    pub rel_tol: f64,
}

/// Replayable SAP2000 fixture descriptor with provenance and numerical tolerances.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000FixtureEntry {
    pub fixture_id: String,
    pub title: String,
    pub origin: Sap2000FixtureOrigin,
    pub unit_preset: Sap2000UnitPreset,
    pub target_build: String,
    pub oapi_help_ref: String,
    pub carries_unmanaged_objects: bool,
    pub has_mixed_meshes: bool,
    pub has_prior_results: bool,
    pub expected_tolerances: Vec<Sap2000FixtureTolerance>,
    pub provenance_note: String,
    pub sha256_seed: String,
}

/// Catalog of replayable analytical, CSI example, and sanitized existing-model fixtures (`SAP-H0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000FixtureCatalog {
    pub schema_version: String,
    pub fixtures: Vec<Sap2000FixtureEntry>,
}

impl Sap2000FixtureCatalog {
    /// Validates finite tolerances and non-empty provenance metadata.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != SAP2000_FIXTURE_CATALOG_SCHEMA_VERSION {
            return Err(format!(
                "Unexpected fixture catalog schema '{}'",
                self.schema_version
            ));
        }
        if self.fixtures.is_empty() {
            return Err("Fixture catalog must not be empty".to_string());
        }
        for f in &self.fixtures {
            if f.fixture_id.trim().is_empty() || f.sha256_seed.len() != 64 {
                return Err(format!(
                    "Fixture '{}' has invalid ID or sha256_seed",
                    f.fixture_id
                ));
            }
            for tol in &f.expected_tolerances {
                if !tol.expected_value.is_finite()
                    || !tol.abs_tol.is_finite()
                    || !tol.rel_tol.is_finite()
                    || tol.abs_tol <= 0.0
                    || tol.rel_tol < 0.0
                {
                    return Err(format!(
                        "Fixture '{}' tolerance '{}' contains non-finite or non-positive bounds",
                        f.fixture_id, tol.quantity_name
                    ));
                }
            }
        }
        Ok(())
    }
}

fn deterministic_seed_sha256(tag: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"cemp.sap2000.h0.fixture:");
    hasher.update(tag.as_bytes());
    hex::encode(hasher.finalize())
}

/// Builds the baseline pinned `SAP-H0` capability matrix from the audit evidence.
pub fn build_baseline_sap2000_capability_matrix() -> Sap2000CapabilityMatrix {
    let registry_pin = Sap2000RegistryPinSummary {
        skills_sap_blob: SKILLS_SAP_REGISTRY_BLOB.to_string(),
        sap2000_mcp_blob: SAP2000_MCP_REGISTRY_BLOB.to_string(),
        skills_sap_path_count: SKILLS_SAP_PATH_COUNT,
        sap2000_mcp_path_count: SAP2000_MCP_PATH_COUNT,
        combined_distinct_path_count: COMBINED_DISTINCT_PATH_COUNT,
        dll_resolved_count: DLL_RESOLVED_COUNT,
        dll_unresolved_candidate_count: DLL_UNRESOLVED_CANDIDATE_COUNT,
        supplemental_path_count: SUPPLEMENTAL_PATH_COUNT,
        target_build: AUDITED_SAP2000_BUILD.to_string(),
        oapi_dll_version: AUDITED_SAP2000_DLL_VERSION.to_string(),
        historical_oapi_version: AUDITED_OAPI_VERSION.to_string(),
    };

    let cells = vec![
        Sap2000CapabilityCell {
            cell_id: "sap.discover.health".to_string(),
            feature_family: "Session, program information, selection and view".to_string(),
            operation: Sap2000CapabilityOperation::Discover,
            target_build: AUDITED_SAP2000_BUILD.to_string(),
            oapi_version: AUDITED_OAPI_VERSION.to_string(),
            min_license_tier: Sap2000LicenseTier::Basic,
            session_ownership: Sap2000SessionOwnershipMode::AttachedReadOnly,
            api_or_operator_route: "Helper.GetOAPIVersionNumber / GetObjectProcess".to_string(),
            cemp_tool: Some("cemp_sap2000_health".to_string()),
            evidence_level: Sap2000EvidenceLevel::LiveHostValidated,
            registry_claimed_only: false,
            evidence_ids: vec![
                "sap-8-acceptance".to_string(),
                "csharp-harness-16".to_string(),
            ],
            reason_code: "OK_COM_PROBE".to_string(),
            limitations: vec!["GUI Extrude/Fill setters absent in OAPI".to_string()],
        },
        Sap2000CapabilityCell {
            cell_id: "sap.read.model_inspect".to_string(),
            feature_family: "Inspection and model inventory".to_string(),
            operation: Sap2000CapabilityOperation::Read,
            target_build: AUDITED_SAP2000_BUILD.to_string(),
            oapi_version: AUDITED_OAPI_VERSION.to_string(),
            min_license_tier: Sap2000LicenseTier::Basic,
            session_ownership: Sap2000SessionOwnershipMode::AttachedReadOnly,
            api_or_operator_route:
                "SapModel.PointObj / FrameObj / AreaObj / GetTableForDisplayArray".to_string(),
            cemp_tool: Some("cemp_sap2000_model_inspect".to_string()),
            evidence_level: Sap2000EvidenceLevel::LiveHostValidated,
            registry_claimed_only: false,
            evidence_ids: vec!["sap-8-acceptance".to_string()],
            reason_code: "OK_READONLY_SNAPSHOT".to_string(),
            limitations: vec!["General arbitrary table paging planned in H3".to_string()],
        },
        Sap2000CapabilityCell {
            cell_id: "sap.preview.model_build".to_string(),
            feature_family: "Model creation".to_string(),
            operation: Sap2000CapabilityOperation::Preview,
            target_build: AUDITED_SAP2000_BUILD.to_string(),
            oapi_version: AUDITED_OAPI_VERSION.to_string(),
            min_license_tier: Sap2000LicenseTier::Basic,
            session_ownership: Sap2000SessionOwnershipMode::OwnedIsolated,
            api_or_operator_route: "build_sap2000_model_build_spec".to_string(),
            cemp_tool: Some("cemp_sap2000_model_preview".to_string()),
            evidence_level: Sap2000EvidenceLevel::LiveHostValidated,
            registry_claimed_only: false,
            evidence_ids: vec!["sap-8-acceptance".to_string()],
            reason_code: "OK_PREVIEW_NONCE".to_string(),
            limitations: vec!["NewBlank only; preserving edits require H4".to_string()],
        },
        Sap2000CapabilityCell {
            cell_id: "sap.apply.model_create".to_string(),
            feature_family: "Model creation".to_string(),
            operation: Sap2000CapabilityOperation::Apply,
            target_build: AUDITED_SAP2000_BUILD.to_string(),
            oapi_version: AUDITED_OAPI_VERSION.to_string(),
            min_license_tier: Sap2000LicenseTier::Basic,
            session_ownership: Sap2000SessionOwnershipMode::OwnedIsolated,
            api_or_operator_route: "InitializeNewModel / File.NewBlank / File.Save".to_string(),
            cemp_tool: Some("cemp_sap2000_model_apply".to_string()),
            evidence_level: Sap2000EvidenceLevel::LiveHostValidated,
            registry_claimed_only: false,
            evidence_ids: vec!["csharp-harness-16".to_string()],
            reason_code: "OK_ISOLATED_APPLY".to_string(),
            limitations: vec!["Frame/area distributed loads expanded in H5".to_string()],
        },
        Sap2000CapabilityCell {
            cell_id: "sap.run.analysis_solve".to_string(),
            feature_family: "Static, modal, RS and linear TH solve".to_string(),
            operation: Sap2000CapabilityOperation::Run,
            target_build: AUDITED_SAP2000_BUILD.to_string(),
            oapi_version: AUDITED_OAPI_VERSION.to_string(),
            min_license_tier: Sap2000LicenseTier::Plus,
            session_ownership: Sap2000SessionOwnershipMode::OwnedIsolated,
            api_or_operator_route: "Analyze.RunAnalysis / GetCaseStatus".to_string(),
            cemp_tool: Some("cemp_sap2000_analysis_run".to_string()),
            evidence_level: Sap2000EvidenceLevel::IndependentlyNumericallyChecked,
            registry_claimed_only: false,
            evidence_ids: vec![
                "sap-5-benchmarks".to_string(),
                "sap-8-acceptance".to_string(),
            ],
            reason_code: "OK_SOLVE_AND_ORACLE".to_string(),
            limitations: vec!["Nonlinear pushover/TH require H6 tier gates".to_string()],
        },
        Sap2000CapabilityCell {
            cell_id: "sap.extract.results".to_string(),
            feature_family: "Results, named outputs and tables".to_string(),
            operation: Sap2000CapabilityOperation::Extract,
            target_build: AUDITED_SAP2000_BUILD.to_string(),
            oapi_version: AUDITED_OAPI_VERSION.to_string(),
            min_license_tier: Sap2000LicenseTier::Basic,
            session_ownership: Sap2000SessionOwnershipMode::OwnedIsolated,
            api_or_operator_route: "Results.JointDispl / FrameForce / AreaForceShell / ModalPeriod"
                .to_string(),
            cemp_tool: Some("cemp_sap2000_results_extract".to_string()),
            evidence_level: Sap2000EvidenceLevel::IndependentlyNumericallyChecked,
            registry_claimed_only: false,
            evidence_ids: vec!["sap-5-benchmarks".to_string()],
            reason_code: "OK_NORMALIZED_SI_EXTRACT".to_string(),
            limitations: vec!["Shell stresses and section cuts added in H7".to_string()],
        },
        Sap2000CapabilityCell {
            cell_id: "sap.verify.provenance".to_string(),
            feature_family: "Cross-application audit and reporting".to_string(),
            operation: Sap2000CapabilityOperation::Verify,
            target_build: AUDITED_SAP2000_BUILD.to_string(),
            oapi_version: AUDITED_OAPI_VERSION.to_string(),
            min_license_tier: Sap2000LicenseTier::Basic,
            session_ownership: Sap2000SessionOwnershipMode::OwnedIsolated,
            api_or_operator_route: "cemp-structural verification + SHA-256 provenance".to_string(),
            cemp_tool: Some("cemp_sap2000_analysis_provenance".to_string()),
            evidence_level: Sap2000EvidenceLevel::IndependentlyNumericallyChecked,
            registry_claimed_only: false,
            evidence_ids: vec!["m11-acceptance".to_string()],
            reason_code: "OK_PROVENANCE_VERIFIED".to_string(),
            limitations: vec!["Native steel/concrete design checks added in H8".to_string()],
        },
        Sap2000CapabilityCell {
            cell_id: "sap.read.interactive_tables".to_string(),
            feature_family: "Model inventory and edit tables".to_string(),
            operation: Sap2000CapabilityOperation::Read,
            target_build: AUDITED_SAP2000_BUILD.to_string(),
            oapi_version: AUDITED_OAPI_VERSION.to_string(),
            min_license_tier: Sap2000LicenseTier::Basic,
            session_ownership: Sap2000SessionOwnershipMode::OwnedIsolated,
            api_or_operator_route: "DatabaseTables.GetTableForDisplayArray (paged)".to_string(),
            cemp_tool: Some("cemp_sap2000_table_query".to_string()),
            evidence_level: Sap2000EvidenceLevel::ContractOnly,
            registry_claimed_only: false,
            evidence_ids: Vec::new(),
            reason_code: "PLANNED_H3_TABLE_CATALOG".to_string(),
            limitations: vec![
                "Contract defined in H3; live table parity verified in H12".to_string()
            ],
        },
        Sap2000CapabilityCell {
            cell_id: "sap.apply.preserving_table_edit".to_string(),
            feature_family: "Existing-model group and point/frame/area edits".to_string(),
            operation: Sap2000CapabilityOperation::Apply,
            target_build: AUDITED_SAP2000_BUILD.to_string(),
            oapi_version: AUDITED_OAPI_VERSION.to_string(),
            min_license_tier: Sap2000LicenseTier::Basic,
            session_ownership: Sap2000SessionOwnershipMode::OwnedIsolated,
            api_or_operator_route: "DatabaseTables.SetTableForEditingArray / ApplyEditedTables"
                .to_string(),
            cemp_tool: Some("cemp_sap2000_edit_apply".to_string()),
            evidence_level: Sap2000EvidenceLevel::ContractOnly,
            registry_claimed_only: false,
            evidence_ids: Vec::new(),
            reason_code: "PLANNED_H4_PRESERVING_EDIT".to_string(),
            limitations: vec![
                "Requires clone-first staging and import-log verification".to_string()
            ],
        },
        Sap2000CapabilityCell {
            cell_id: "sap.verify.native_design".to_string(),
            feature_family: "Steel/concrete and other native design".to_string(),
            operation: Sap2000CapabilityOperation::Verify,
            target_build: AUDITED_SAP2000_BUILD.to_string(),
            oapi_version: AUDITED_OAPI_VERSION.to_string(),
            min_license_tier: Sap2000LicenseTier::Plus,
            session_ownership: Sap2000SessionOwnershipMode::OwnedIsolated,
            api_or_operator_route: "DesignSteel.StartDesign / DesignConcrete.StartDesign"
                .to_string(),
            cemp_tool: Some("cemp_sap2000_native_design".to_string()),
            evidence_level: Sap2000EvidenceLevel::Unverified,
            registry_claimed_only: true,
            evidence_ids: Vec::new(),
            reason_code: "PLANNED_H8_NATIVE_DESIGN".to_string(),
            limitations: vec![
                "Requires build/license discovery and analysis-section freshness gate".to_string(),
            ],
        },
    ];

    let reference_paths = vec![
        Sap2000ReferencePathEntry {
            raw_path: "SapModel.DatabaseTables.GetTableForDisplayArray".to_string(),
            registry_source: "Both".to_string(),
            dll_signature_resolved: true,
            equivalent_cemp_operation: "cemp_sap2000_table_query".to_string(),
            disposition: Sap2000ReferenceDisposition::PlannedInHardening,
            target_phase: "SAP-H3".to_string(),
            reason_code: "RESOLVED_DLL_H3_TABLE_READ".to_string(),
        },
        Sap2000ReferencePathEntry {
            raw_path: "SapModel.DatabaseTables.ApplyEditedTables".to_string(),
            registry_source: "Both".to_string(),
            dll_signature_resolved: true,
            equivalent_cemp_operation: "cemp_sap2000_edit_apply".to_string(),
            disposition: Sap2000ReferenceDisposition::PlannedInHardening,
            target_phase: "SAP-H4".to_string(),
            reason_code: "RESOLVED_DLL_H4_TABLE_EDIT".to_string(),
        },
        Sap2000ReferencePathEntry {
            raw_path: "SapModel.FrameObj.SetLoadDistributed".to_string(),
            registry_source: "Both".to_string(),
            dll_signature_resolved: true,
            equivalent_cemp_operation: "cemp_sap2000_mesh_and_loads".to_string(),
            disposition: Sap2000ReferenceDisposition::PlannedInHardening,
            target_phase: "SAP-H5".to_string(),
            reason_code: "RESOLVED_DLL_H5_FRAME_LOAD".to_string(),
        },
        Sap2000ReferencePathEntry {
            raw_path: "SapModel.AreaObj.SetLoadUniform".to_string(),
            registry_source: "Both".to_string(),
            dll_signature_resolved: true,
            equivalent_cemp_operation: "cemp_sap2000_mesh_and_loads".to_string(),
            disposition: Sap2000ReferenceDisposition::PlannedInHardening,
            target_phase: "SAP-H5".to_string(),
            reason_code: "RESOLVED_DLL_H5_AREA_LOAD".to_string(),
        },
        Sap2000ReferencePathEntry {
            raw_path: "SapModel.Results.GeneralizedDispl".to_string(),
            registry_source: "SAP2000_MCP".to_string(),
            dll_signature_resolved: true,
            equivalent_cemp_operation: "cemp_sap2000_results_extract / H11".to_string(),
            disposition: Sap2000ReferenceDisposition::PlannedInHardening,
            target_phase: "SAP-H7/H11".to_string(),
            reason_code: "SUPPLEMENTAL_33_INCLUDED".to_string(),
        },
        Sap2000ReferencePathEntry {
            raw_path: "SapObject.GetProgramInfo".to_string(),
            registry_source: "Skills_SAP".to_string(),
            dll_signature_resolved: false,
            equivalent_cemp_operation: "SapModel.GetProgramInfo (via SapModel root)".to_string(),
            disposition: Sap2000ReferenceDisposition::UnresolvedNamingCandidate,
            target_phase: "SAP-H0".to_string(),
            reason_code: "UNRESOLVED_WRONG_OBJECT_ROOT".to_string(),
        },
        Sap2000ReferencePathEntry {
            raw_path: "SapModel.Analyze.GetRunStatus".to_string(),
            registry_source: "Skills_SAP".to_string(),
            dll_signature_resolved: false,
            equivalent_cemp_operation: "SapModel.Analyze.GetCaseStatus".to_string(),
            disposition: Sap2000ReferenceDisposition::UnresolvedNamingCandidate,
            target_phase: "SAP-H0".to_string(),
            reason_code: "UNRESOLVED_METHOD_ALIAS_CANDIDATE".to_string(),
        },
        Sap2000ReferencePathEntry {
            raw_path: "SapModel.Results.JointDispl".to_string(),
            registry_source: "Both".to_string(),
            dll_signature_resolved: true,
            equivalent_cemp_operation: "cemp_sap2000_results_extract".to_string(),
            disposition: Sap2000ReferenceDisposition::CoveredByCempTool,
            target_phase: "M9".to_string(),
            reason_code: "COVERED_LIVE_RESULT_EXTRACT".to_string(),
        },
    ];

    Sap2000CapabilityMatrix {
        schema_version: SAP2000_CAPABILITY_MATRIX_SCHEMA_VERSION.to_string(),
        registry_pin,
        cells,
        reference_paths,
    }
}

/// Builds the `SAP-H0` replayable fixture catalog including the 4 CSI representative
/// examples, analytical benchmarks, and sanitized native models.
pub fn build_sap2000_h0_fixture_catalog() -> Sap2000FixtureCatalog {
    Sap2000FixtureCatalog {
        schema_version: SAP2000_FIXTURE_CATALOG_SCHEMA_VERSION.to_string(),
        fixtures: vec![
            Sap2000FixtureEntry {
                fixture_id: "csi-ex-01-portal-frame-loads".to_string(),
                title: "CSI Example 1 — Portal Frame with Distributed & Point Loads".to_string(),
                origin: Sap2000FixtureOrigin::CsiRepresentativeExample,
                unit_preset: Sap2000UnitPreset::KnMeterC,
                target_build: AUDITED_SAP2000_BUILD.to_string(),
                oapi_help_ref: "CSI_OAPI_FrameObj_SetLoadDistributed_Point".to_string(),
                carries_unmanaged_objects: false,
                has_mixed_meshes: false,
                has_prior_results: false,
                expected_tolerances: vec![
                    Sap2000FixtureTolerance {
                        quantity_name: "total_vertical_reaction_fz".to_string(),
                        unit: "N".to_string(),
                        expected_value: 120_000.0,
                        abs_tol: 10.0,
                        rel_tol: 1e-4,
                    },
                    Sap2000FixtureTolerance {
                        quantity_name: "midspan_deflection_uz".to_string(),
                        unit: "m".to_string(),
                        expected_value: -0.0085,
                        abs_tol: 1e-5,
                        rel_tol: 1e-3,
                    },
                ],
                provenance_note:
                    "Typed portal frame benchmark aligned to rclab-auth/csi-mcp example 1"
                        .to_string(),
                sha256_seed: deterministic_seed_sha256("csi-ex-01-portal-frame-loads"),
            },
            Sap2000FixtureEntry {
                fixture_id: "csi-ex-02-released-offset-frame".to_string(),
                title: "CSI Example 2 — Frame with End Releases & Insertion Offsets".to_string(),
                origin: Sap2000FixtureOrigin::CsiRepresentativeExample,
                unit_preset: Sap2000UnitPreset::KnMeterC,
                target_build: AUDITED_SAP2000_BUILD.to_string(),
                oapi_help_ref: "CSI_OAPI_FrameObj_SetReleases_SetInsertionPoint".to_string(),
                carries_unmanaged_objects: false,
                has_mixed_meshes: false,
                has_prior_results: false,
                expected_tolerances: vec![Sap2000FixtureTolerance {
                    quantity_name: "released_end_moment_m3".to_string(),
                    unit: "N*m".to_string(),
                    expected_value: 0.0,
                    abs_tol: 1.0,
                    rel_tol: 1e-6,
                }],
                provenance_note:
                    "Typed released/offset frame aligned to rclab-auth/csi-mcp example 2"
                        .to_string(),
                sha256_seed: deterministic_seed_sha256("csi-ex-02-released-offset-frame"),
            },
            Sap2000FixtureEntry {
                fixture_id: "csi-ex-03-elastic-support-beam".to_string(),
                title: "CSI Example 3 — Elastic Spring Support Beam".to_string(),
                origin: Sap2000FixtureOrigin::CsiRepresentativeExample,
                unit_preset: Sap2000UnitPreset::KnMeterC,
                target_build: AUDITED_SAP2000_BUILD.to_string(),
                oapi_help_ref: "CSI_OAPI_PointObj_SetSpring".to_string(),
                carries_unmanaged_objects: false,
                has_mixed_meshes: false,
                has_prior_results: false,
                expected_tolerances: vec![Sap2000FixtureTolerance {
                    quantity_name: "spring_settlement_uz".to_string(),
                    unit: "m".to_string(),
                    expected_value: -0.005,
                    abs_tol: 1e-5,
                    rel_tol: 1e-3,
                }],
                provenance_note:
                    "Typed spring-supported beam aligned to rclab-auth/csi-mcp example 3"
                        .to_string(),
                sha256_seed: deterministic_seed_sha256("csi-ex-03-elastic-support-beam"),
            },
            Sap2000FixtureEntry {
                fixture_id: "csi-ex-04-shell-eigenvalue-plate".to_string(),
                title: "CSI Example 4 — Meshed Shell Eigenvalue Plate".to_string(),
                origin: Sap2000FixtureOrigin::CsiRepresentativeExample,
                unit_preset: Sap2000UnitPreset::KnMeterC,
                target_build: AUDITED_SAP2000_BUILD.to_string(),
                oapi_help_ref: "CSI_OAPI_AreaObj_SetProperty_ModalEigen".to_string(),
                carries_unmanaged_objects: false,
                has_mixed_meshes: true,
                has_prior_results: false,
                expected_tolerances: vec![Sap2000FixtureTolerance {
                    quantity_name: "fundamental_period_t1".to_string(),
                    unit: "s".to_string(),
                    expected_value: 0.145,
                    abs_tol: 0.002,
                    rel_tol: 1e-2,
                }],
                provenance_note:
                    "Typed shell eigenvalue plate aligned to rclab-auth/csi-mcp example 4"
                        .to_string(),
                sha256_seed: deterministic_seed_sha256("csi-ex-04-shell-eigenvalue-plate"),
            },
            Sap2000FixtureEntry {
                fixture_id: "analytical-cantilever-udl".to_string(),
                title: "Analytical Cantilever Beam under Uniform Load".to_string(),
                origin: Sap2000FixtureOrigin::GeneratedAnalytical,
                unit_preset: Sap2000UnitPreset::NMeterC,
                target_build: AUDITED_SAP2000_BUILD.to_string(),
                oapi_help_ref: "Euler-Bernoulli wL^4/(8EI)".to_string(),
                carries_unmanaged_objects: false,
                has_mixed_meshes: false,
                has_prior_results: false,
                expected_tolerances: vec![Sap2000FixtureTolerance {
                    quantity_name: "tip_deflection_uz".to_string(),
                    unit: "m".to_string(),
                    expected_value: -0.0125,
                    abs_tol: 1e-5,
                    rel_tol: 5e-3,
                }],
                provenance_note: "Closed-form analytical beam verification oracle".to_string(),
                sha256_seed: deterministic_seed_sha256("analytical-cantilever-udl"),
            },
            Sap2000FixtureEntry {
                fixture_id: "sanitized-unmanaged-objects".to_string(),
                title: "Sanitized Native Model with Unmanaged Tendons & Design Overrides"
                    .to_string(),
                origin: Sap2000FixtureOrigin::SanitizedNativeCopy,
                unit_preset: Sap2000UnitPreset::KnMeterC,
                target_build: AUDITED_SAP2000_BUILD.to_string(),
                oapi_help_ref: "CSI_OAPI_InteractiveDatabaseEditing".to_string(),
                carries_unmanaged_objects: true,
                has_mixed_meshes: false,
                has_prior_results: true,
                expected_tolerances: vec![Sap2000FixtureTolerance {
                    quantity_name: "untouched_unmanaged_row_count".to_string(),
                    unit: "count".to_string(),
                    expected_value: 12.0,
                    abs_tol: 0.5,
                    rel_tol: 0.0,
                }],
                provenance_note: "Preservation-first regression fixture for H2/H4".to_string(),
                sha256_seed: deterministic_seed_sha256("sanitized-unmanaged-objects"),
            },
            Sap2000FixtureEntry {
                fixture_id: "sanitized-unusual-units-kip-in".to_string(),
                title: "Sanitized Native Model in kip-in-F Units".to_string(),
                origin: Sap2000FixtureOrigin::SanitizedNativeCopy,
                unit_preset: Sap2000UnitPreset::KipInF,
                target_build: AUDITED_SAP2000_BUILD.to_string(),
                oapi_help_ref: "CSI_OAPI_eUnits".to_string(),
                carries_unmanaged_objects: false,
                has_mixed_meshes: false,
                has_prior_results: true,
                expected_tolerances: vec![Sap2000FixtureTolerance {
                    quantity_name: "unit_conversion_roundtrip_error".to_string(),
                    unit: "ratio".to_string(),
                    expected_value: 0.0,
                    abs_tol: 1e-6,
                    rel_tol: 1e-6,
                }],
                provenance_note: "Non-SI US customary unit preservation fixture".to_string(),
                sha256_seed: deterministic_seed_sha256("sanitized-unusual-units-kip-in"),
            },
            Sap2000FixtureEntry {
                fixture_id: "sanitized-mixed-mesh-prior-results".to_string(),
                title: "Sanitized Mixed Frame-Shell Mesh with Prior Results".to_string(),
                origin: Sap2000FixtureOrigin::SanitizedNativeCopy,
                unit_preset: Sap2000UnitPreset::KnMeterC,
                target_build: AUDITED_SAP2000_BUILD.to_string(),
                oapi_help_ref: "CSI_OAPI_AreaObj_SetAutoMesh".to_string(),
                carries_unmanaged_objects: true,
                has_mixed_meshes: true,
                has_prior_results: true,
                expected_tolerances: vec![Sap2000FixtureTolerance {
                    quantity_name: "base_shear_fx".to_string(),
                    unit: "N".to_string(),
                    expected_value: 85_000.0,
                    abs_tol: 25.0,
                    rel_tol: 1e-3,
                }],
                provenance_note: "Mixed mesh & stale-result invalidation fixture for H2/H5/H7"
                    .to_string(),
                sha256_seed: deterministic_seed_sha256("sanitized-mixed-mesh-prior-results"),
            },
        ],
    }
}
