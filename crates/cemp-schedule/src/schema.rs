//! Schema versioning, aggregate `ScheduleModel`, canonical hashing, and CEMP revision binding.

use crate::activity::Activity;
use crate::calendar::Calendar;
use crate::constraints::ScheduleConstraint;
use crate::cost::{CostAccount, ExchangeRateRecord};
use crate::dependency::Dependency;
use crate::extraction_provenance::EvidenceReference;
use crate::ids::SourceDocumentId;
use crate::project::Project;
use crate::resource::{Resource, ResourceAssignment};
use crate::result::ScheduleCalculationResult;
use crate::wbs::WbsElement;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use thiserror::Error;

/// Current canonical schema version for [`ScheduleModel`].
pub const SCHEDULE_MODEL_SCHEMA_VERSION: &str = "cemp.schedule.model.v1";

/// Current canonical schema version for [`ScheduleCalculationResult`].
pub const SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION: &str = "cemp.schedule.cpm_result.v1";

/// Deterministic vendor-neutral extension map keyed by adapter namespace
/// (for example `"primavera_p6"` or `"ms_project"`) and field name.
pub type ExtensionMap = BTreeMap<String, BTreeMap<String, serde_json::Value>>;

/// Errors arising from schema parsing, unsupported versions, or canonical hashing.
#[derive(Error, Debug)]
pub enum ScheduleSchemaError {
    #[error("Malformed JSON payload: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Unsupported schedule schema_version '{found}'; expected '{expected}'")]
    UnsupportedSchemaVersion { found: String, expected: String },
    #[error("Missing required top-level field 'schema_version'")]
    MissingSchemaVersion,
}

/// Authority and verification stage reached by a schedule model.
///
/// Explicitly distinct from structural `VerificationLevel::EngineeringChecked`:
/// schema/domain validity of a schedule model never grants engineering approval.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleAuthorityStatus {
    /// Unvalidated or in-progress model draft.
    Draft,
    /// Passed M7.1 canonical schema and referential validation only.
    ModelSchemaValidated,
    /// Deterministic CPM and/or cost calculations verified (M7.2/M7.3).
    CalculationVerified,
    /// Reviewed and explicitly approved by a human operator (M7.4).
    HumanReviewed,
}

/// Lightweight provenance reference to a source or exported artifact in a CEMP workspace.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArtifactProvenanceRef {
    pub artifact_id: String,
    pub path: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Clean revision-binding contract linking a schedule model to `cemp-project` without
/// coupling `cemp-schedule` directly to structural analysis or filesystem I/O.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CempRevisionBinding {
    /// Associated `cemp-project` project ID (e.g. `"CEMP-1234ABCD"`), when bound to a workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cemp_project_id: Option<String>,
    /// Upstream `cemp-project` revision counter at binding time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cemp_project_revision: Option<u64>,
    /// Monotonic schedule model revision (>= 1).
    pub schedule_revision: u64,
    /// Optional SHA-256 digest of the canonical schedule model payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_sha256: Option<String>,
    /// Source document artifacts (e.g., extracted PDF, imported XER/PMXML).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_artifacts: Vec<ArtifactProvenanceRef>,
    /// Exported deliverable artifacts (e.g., generated XER/PMXML/reports).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub export_artifacts: Vec<ArtifactProvenanceRef>,
}

impl Default for CempRevisionBinding {
    fn default() -> Self {
        Self {
            cemp_project_id: None,
            cemp_project_revision: None,
            schedule_revision: 1,
            model_sha256: None,
            source_artifacts: Vec::new(),
            export_artifacts: Vec::new(),
        }
    }
}

/// Source document & field-level provenance attached to canonical activities extracted
/// from external documents and reviewed for CEMP scheduling.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceProvenance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_document: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_document_id: Option<SourceDocumentId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_document_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uncertainty_flags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence_note: Option<String>,
    /// Field-level evidence mapping (`field_name -> Vec<EvidenceReference>`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub field_provenance: BTreeMap<String, Vec<EvidenceReference>>,
    /// External pre-calculated schedule/CPM notes preserved strictly as reference context
    /// (never imported into [`ScheduleCalculationResult`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub external_reference_notes: Vec<String>,
}

/// Complete canonical schedule model aggregate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleModel {
    pub schema_version: String,
    pub project: Project,
    #[serde(default)]
    pub wbs: Vec<WbsElement>,
    #[serde(default)]
    pub activities: Vec<Activity>,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
    #[serde(default)]
    pub calendars: Vec<Calendar>,
    #[serde(default)]
    pub resources: Vec<Resource>,
    #[serde(default)]
    pub resource_assignments: Vec<ResourceAssignment>,
    #[serde(default)]
    pub cost_accounts: Vec<CostAccount>,
    #[serde(default)]
    pub exchange_rates: Vec<ExchangeRateRecord>,
    #[serde(default)]
    pub constraints: Vec<ScheduleConstraint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculation_results: Option<ScheduleCalculationResult>,
    pub revision: CempRevisionBinding,
    pub authority_status: ScheduleAuthorityStatus,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}

impl ScheduleModel {
    /// Constructs a new empty [`ScheduleModel`] at the current canonical schema version.
    pub fn new(project: Project) -> Self {
        Self {
            schema_version: SCHEDULE_MODEL_SCHEMA_VERSION.to_string(),
            project,
            wbs: Vec::new(),
            activities: Vec::new(),
            dependencies: Vec::new(),
            calendars: Vec::new(),
            resources: Vec::new(),
            resource_assignments: Vec::new(),
            cost_accounts: Vec::new(),
            exchange_rates: Vec::new(),
            constraints: Vec::new(),
            calculation_results: None,
            revision: CempRevisionBinding::default(),
            authority_status: ScheduleAuthorityStatus::Draft,
            adapter_extensions: ExtensionMap::new(),
        }
    }

    /// Parses a [`ScheduleModel`] from JSON, checking `schema_version` explicitly before full deserialization.
    pub fn from_json_str(json: &str) -> Result<Self, ScheduleSchemaError> {
        let raw_value: serde_json::Value = serde_json::from_str(json)?;
        let version = raw_value
            .get("schema_version")
            .and_then(|v| v.as_str())
            .ok_or(ScheduleSchemaError::MissingSchemaVersion)?;
        if version != SCHEDULE_MODEL_SCHEMA_VERSION {
            return Err(ScheduleSchemaError::UnsupportedSchemaVersion {
                found: version.to_string(),
                expected: SCHEDULE_MODEL_SCHEMA_VERSION.to_string(),
            });
        }
        Ok(serde_json::from_value(raw_value)?)
    }

    /// Returns a canonically sorted clone of this model for deterministic serialization and hashing.
    ///
    /// Note: `revision.model_sha256` is excluded when computing the canonical hash via
    /// [`Self::canonical_sha256`], while collection ordering is normalized deterministically.
    pub fn canonicalized(&self) -> Self {
        let mut copy = self.clone();
        copy.wbs.sort_by(|a, b| {
            (a.display_order, &a.wbs_code, &a.wbs_id).cmp(&(
                b.display_order,
                &b.wbs_code,
                &b.wbs_id,
            ))
        });
        copy.activities.sort_by(|a, b| {
            (&a.activity_id, &a.activity_code).cmp(&(&b.activity_id, &b.activity_code))
        });
        copy.dependencies.sort_by(|a, b| {
            (
                &a.predecessor_activity_id,
                &a.successor_activity_id,
                a.relationship_type,
                &a.dependency_id,
            )
                .cmp(&(
                    &b.predecessor_activity_id,
                    &b.successor_activity_id,
                    b.relationship_type,
                    &b.dependency_id,
                ))
        });
        for cal in &mut copy.calendars {
            cal.holidays.sort();
            cal.exceptions.sort();
        }
        copy.calendars
            .sort_by(|a, b| a.calendar_id.cmp(&b.calendar_id));
        copy.resources.sort_by(|a, b| {
            (&a.resource_id, &a.resource_code).cmp(&(&b.resource_id, &b.resource_code))
        });
        copy.resource_assignments
            .sort_by(|a, b| a.resource_assignment_id.cmp(&b.resource_assignment_id));
        copy.cost_accounts.sort_by(|a, b| {
            (&a.cost_account_id, &a.account_code).cmp(&(&b.cost_account_id, &b.account_code))
        });
        copy.exchange_rates.sort_by(|a, b| {
            (
                &a.source_currency,
                &a.target_currency,
                a.effective_date,
                &a.rate_source,
            )
                .cmp(&(
                    &b.source_currency,
                    &b.target_currency,
                    b.effective_date,
                    &b.rate_source,
                ))
        });
        copy.constraints
            .sort_by(|a, b| a.constraint_id.cmp(&b.constraint_id));
        if let Some(res) = &mut copy.calculation_results {
            for act_res in res.activity_results.values_mut() {
                act_res.critical_path_ids.sort();
            }
            res.critical_paths
                .sort_by(|a, b| a.critical_path_id.cmp(&b.critical_path_id));
        }
        copy.revision.source_artifacts.sort();
        copy.revision.export_artifacts.sort();
        copy
    }

    /// Serializes the model in deterministic canonical JSON (sorted collections and keys).
    pub fn to_canonical_json(&self) -> Result<String, ScheduleSchemaError> {
        let canonical = self.canonicalized();
        Ok(serde_json::to_string(&canonical)?)
    }

    /// Serializes the model in deterministic pretty-printed canonical JSON.
    pub fn to_canonical_json_pretty(&self) -> Result<String, ScheduleSchemaError> {
        let canonical = self.canonicalized();
        Ok(serde_json::to_string_pretty(&canonical)?)
    }

    /// Computes a deterministic SHA-256 digest over the canonicalized model payload
    /// (excluding `revision.model_sha256` itself so the digest can be stored in that field).
    pub fn canonical_sha256(&self) -> Result<String, ScheduleSchemaError> {
        let mut canonical = self.canonicalized();
        canonical.revision.model_sha256 = None;
        let bytes = serde_json::to_vec(&canonical)?;
        Ok(hex::encode(Sha256::digest(&bytes)))
    }
}
