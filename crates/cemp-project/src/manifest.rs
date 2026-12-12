//! Artifact Manifest management, workspace containment security, and SHA-256 verification.
//!
//! Separates cryptographic integrity (Valid, Modified, Missing, InvalidPath) from
//! revision freshness (Current, Stale). Guarantees that stale or tampered artifacts
//! are never reported as valid deliverables.
//!
//! Workspace path policy: relative paths only; symlinks and Windows junctions are
//! allowed only when their canonical target remains inside the canonical workspace
//! root. For a not-yet-existing leaf, the nearest existing ancestor is checked.
//! The workspace root is itself the explicitly selected trust boundary. This
//! canonical-path check reduces traversal risk but is not an OS-level race-free
//! directory handle; callers must not allow an untrusted local process to mutate
//! workspace path components concurrently with file operations.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ManifestError {
    #[error("I/O error during artifact verification: {0}")]
    Io(#[from] io::Error),
    #[error("Path traversal detected or absolute path forbidden: {0}")]
    InvalidPath(String),
    #[error("Path escapes workspace containment (symlink/junction/canonical check): {0}")]
    WorkspaceEscape(String),
    #[error("Artifact not found: {0}")]
    ArtifactNotFound(String),
    #[error("Path points to a directory, expected a file: {0}")]
    IsADirectory(String),
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("Duplicate analysis_id '{0}': existing analysis provenance records are immutable")]
    DuplicateAnalysisId(String),
    #[error("Revision or project mismatch: {0}")]
    RevisionMismatch(String),
    #[error("Cryptographic integrity mismatch: {0}")]
    IntegrityMismatch(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactType {
    DrawingDxf,
    DrawingDwg,
    ScheduleXlsx,
    ScheduleXer,
    SchedulePmxml,
    ModelSdb,
    ModelRf6,
    AnalysisResultJson,
    ScientificResultJson,
    ReportPdf,
    MetadataJson,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactEntry {
    /// Relative path within the workspace (normalized forward slashes)
    pub path: String,
    pub artifact_type: ArtifactType,
    /// SHA-256 hash of the artifact content on disk
    pub sha256: String,
    pub size_bytes: u64,
    /// Whether this artifact was marked stale due to project revision changes
    pub stale: bool,
    /// Upstream source model revision at time of artifact generation
    pub source_revision: u64,
}

/// Legacy v1 RFEM-specific provenance schema identifier preserved for backward verification.
pub const LEGACY_RFEM_PROVENANCE_SCHEMA_VERSION_V1: &str = "cemp.analysis.provenance.v1";

/// Canonical vendor-neutral analysis provenance schema identifier.
pub const ANALYSIS_PROVENANCE_SCHEMA_VERSION: &str = "cemp.analysis.provenance.v2";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadingFactorEntry {
    pub load_case_id: u32,
    pub factor: f64,
}

/// Immutable, cryptographically hashed vendor-neutral provenance record for a structural or
/// scientific analysis run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnalysisProvenanceRecord {
    pub schema_version: String,
    pub project_id: String,
    pub manifest_sha256: String,
    pub solver_name: String,
    pub solver_version: String,
    pub api_version: String,
    pub model_name: String,
    pub model_guid: String,
    pub model_revision: u64,
    pub model_sha256: String,
    pub analysis_id: String,
    pub executed_at: String,
    pub load_case_ids: Vec<u32>,
    pub load_combination_ids: Vec<u32>,
    #[serde(default)]
    pub loading_factors: BTreeMap<String, Vec<LoadingFactorEntry>>,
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
struct AnalysisProvenanceRecordSerdeCompat {
    pub schema_version: String,
    pub project_id: String,
    pub manifest_sha256: String,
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
    // Legacy v1 RFEM-specific aliases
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
    pub loading_factors: BTreeMap<String, Vec<LoadingFactorEntry>>,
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

impl<'de> Deserialize<'de> for AnalysisProvenanceRecord {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = AnalysisProvenanceRecordSerdeCompat::deserialize(deserializer)?;
        let used_legacy_rfem = raw.rfem_model_name.is_some()
            || raw.rfem_model_guid.is_some()
            || raw.rfem_version.is_some()
            || raw.dlubal_api_version.is_some();

        let solver_name = raw.solver_name.unwrap_or_else(|| {
            if used_legacy_rfem || raw.schema_version == LEGACY_RFEM_PROVENANCE_SCHEMA_VERSION_V1 {
                "Dlubal RFEM".to_string()
            } else {
                "UNKNOWN".to_string()
            }
        });
        let solver_version = raw
            .solver_version
            .or(raw.rfem_version)
            .unwrap_or_else(|| "UNKNOWN".to_string());
        let api_version = raw
            .api_version
            .or(raw.dlubal_api_version)
            .unwrap_or_else(|| "UNKNOWN".to_string());
        let model_name = raw
            .model_name
            .or(raw.rfem_model_name)
            .unwrap_or_else(|| "UNKNOWN".to_string());
        let model_guid = raw
            .model_guid
            .or(raw.rfem_model_guid)
            .unwrap_or_else(|| "UNKNOWN".to_string());

        Ok(Self {
            schema_version: raw.schema_version,
            project_id: raw.project_id,
            manifest_sha256: raw.manifest_sha256,
            solver_name,
            solver_version,
            api_version,
            model_name,
            model_guid,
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

impl AnalysisProvenanceRecord {
    /// Validates every declared unit string in `result_units` against [`cemp_units::EngineeringUnit`].
    pub fn validate_result_units(&self) -> Result<(), ManifestError> {
        for (quantity, unit_label) in &self.result_units {
            cemp_units::EngineeringUnit::parse(unit_label).ok_or_else(|| {
                ManifestError::IntegrityMismatch(format!(
                    "Unrecognized unit '{}' for analysis result quantity '{}'",
                    unit_label, quantity
                ))
            })?;
        }
        Ok(())
    }

    /// Computes canonical SHA-256 over all immutable provenance fields (excluding `record_sha256`).
    ///
    /// Preserves exact v1 hash layout for `cemp.analysis.provenance.v1` RFEM records so archived
    /// v1 golden fixtures verify deterministically, and uses the vendor-neutral v2 payload layout
    /// for `cemp.analysis.provenance.v2` and all multi-solver records.
    pub fn compute_record_sha256(&self) -> Result<String, ManifestError> {
        if self.schema_version == LEGACY_RFEM_PROVENANCE_SCHEMA_VERSION_V1
            && self.solver_extensions.is_empty()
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
                loading_factors: &'a BTreeMap<String, Vec<LoadingFactorEntry>>,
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
            loading_factors: &'a BTreeMap<String, Vec<LoadingFactorEntry>>,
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

    /// Populates `record_sha256` from the canonical payload.
    pub fn seal(mut self) -> Result<Self, ManifestError> {
        self.record_sha256 = self.compute_record_sha256()?;
        Ok(self)
    }

    /// Verifies that `record_sha256` matches the canonical payload digest.
    pub fn verify_record_sha256(&self) -> Result<bool, ManifestError> {
        let actual = self.compute_record_sha256()?;
        Ok(!self.record_sha256.is_empty() && actual == self.record_sha256)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaleAnalysisNotice {
    pub analysis_id: String,
    pub recorded_model_revision: u64,
    pub current_project_revision: u64,
    pub is_stale: bool,
    pub record_sha256_valid: bool,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisRecordVerification {
    pub analysis_id: String,
    pub valid: bool,
    pub record_sha256_valid: bool,
    pub project_id_matches: bool,
    pub revision_current: bool,
    pub model_sha256_matches: bool,
    pub result_sha256_matches: bool,
    pub manifest_sha256_matches: bool,
    pub failures: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtifactManifest {
    pub manifest_version: String,
    pub project_id: String,
    pub project_revision: u64,
    /// Non-canonical metadata (excluded from deterministic content hash)
    pub created_at: String,
    pub artifacts: Vec<ArtifactEntry>,
    /// Immutable analysis provenance records bound to project revisions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub analysis_records: Vec<AnalysisProvenanceRecord>,
}

/// Cryptographic content integrity status on disk
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactIntegrity {
    /// Content hash matches recorded manifest hash exactly
    Valid,
    /// Content hash differs from manifest (file was modified or tampered with)
    Modified,
    /// File does not exist on disk
    Missing,
    /// Path violates security containment (traversal, symlink escape, or directory)
    InvalidPath,
}

/// Revision freshness status relative to current project revision
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactFreshness {
    /// Generated from current project revision
    Current,
    /// Stale; upstream project revision has bumped since generation
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactVerificationItem {
    pub path: String,
    pub integrity: ArtifactIntegrity,
    pub freshness: ArtifactFreshness,
    /// True ONLY if integrity == Valid AND freshness == Current
    pub is_deliverable: bool,
    pub expected_sha256: String,
    pub actual_sha256: Option<String>,
    pub size_bytes: Option<u64>,
    pub error_details: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestVerificationReport {
    pub project_id: String,
    pub project_revision: u64,
    /// True ONLY if ALL artifacts are deliverable (integrity == Valid AND freshness == Current)
    pub is_all_valid: bool,
    pub total_artifacts: usize,
    pub valid_count: usize,
    pub modified_count: usize,
    pub missing_count: usize,
    pub stale_count: usize,
    pub items: Vec<ArtifactVerificationItem>,
}

impl ArtifactManifest {
    pub fn new(project_id: impl Into<String>, project_revision: u64) -> Self {
        Self {
            manifest_version: "1.1.0".to_string(),
            project_id: project_id.into(),
            project_revision,
            created_at: chrono::Utc::now().to_rfc3339(),
            artifacts: Vec::new(),
            analysis_records: Vec::new(),
        }
    }

    /// Computes a deterministic SHA-256 over project identity, revision, and artifact entries
    /// (excluding `created_at` and `analysis_records` so analysis provenance records can bind to it).
    pub fn canonical_manifest_sha256(&self) -> Result<String, ManifestError> {
        #[derive(Serialize)]
        struct CanonicalManifest<'a> {
            manifest_version: &'a str,
            project_id: &'a str,
            project_revision: u64,
            artifacts: &'a [ArtifactEntry],
        }
        let payload = CanonicalManifest {
            manifest_version: &self.manifest_version,
            project_id: &self.project_id,
            project_revision: self.project_revision,
            artifacts: &self.artifacts,
        };
        let bytes = serde_json::to_vec(&payload)?;
        Ok(hex::encode(Sha256::digest(&bytes)))
    }

    /// Appends an immutable `AnalysisProvenanceRecord` after verifying its SHA-256, project ID,
    /// current revision binding, and uniqueness of `analysis_id`.
    pub fn register_analysis_record(
        &mut self,
        record: AnalysisProvenanceRecord,
    ) -> Result<(), ManifestError> {
        if self
            .analysis_records
            .iter()
            .any(|r| r.analysis_id == record.analysis_id)
        {
            return Err(ManifestError::DuplicateAnalysisId(record.analysis_id));
        }
        if record.project_id != self.project_id {
            return Err(ManifestError::RevisionMismatch(format!(
                "Analysis record project_id '{}' does not match manifest project_id '{}'",
                record.project_id, self.project_id
            )));
        }
        if record.model_revision != self.project_revision {
            return Err(ManifestError::RevisionMismatch(format!(
                "Cannot attach analysis '{}' from revision {} to manifest revision {}",
                record.analysis_id, record.model_revision, self.project_revision
            )));
        }
        if !record.verify_record_sha256()? {
            return Err(ManifestError::IntegrityMismatch(format!(
                "Analysis record '{}' failed record_sha256 verification",
                record.analysis_id
            )));
        }
        let expected_manifest_sha = self.canonical_manifest_sha256()?;
        if record.manifest_sha256 != "UNKNOWN" && record.manifest_sha256 != expected_manifest_sha {
            return Err(ManifestError::IntegrityMismatch(format!(
                "Analysis record '{}' manifest_sha256 '{}' does not match manifest '{}'",
                record.analysis_id, record.manifest_sha256, expected_manifest_sha
            )));
        }
        self.analysis_records.push(record);
        Ok(())
    }

    /// Returns all stale or tampered analysis records relative to `self.project_revision`.
    pub fn detect_stale_analysis_records(&self) -> Vec<StaleAnalysisNotice> {
        self.analysis_records
            .iter()
            .filter_map(|r| {
                let sha_ok = r.verify_record_sha256().unwrap_or(false);
                let is_stale = r.model_revision != self.project_revision;
                if is_stale || !sha_ok {
                    let mut reasons = Vec::new();
                    if is_stale {
                        reasons.push(format!(
                            "analysis recorded for revision {} but manifest is at revision {}",
                            r.model_revision, self.project_revision
                        ));
                    }
                    if !sha_ok {
                        reasons.push("record_sha256 verification failed".to_string());
                    }
                    Some(StaleAnalysisNotice {
                        analysis_id: r.analysis_id.clone(),
                        recorded_model_revision: r.model_revision,
                        current_project_revision: self.project_revision,
                        is_stale,
                        record_sha256_valid: sha_ok,
                        reason: reasons.join("; "),
                    })
                } else {
                    None
                }
            })
            .collect()
    }

    /// Verifies a registered analysis record against current manifest state and optional model/result hashes.
    pub fn verify_analysis_record(
        &self,
        analysis_id: &str,
        expected_model_sha256: Option<&str>,
        expected_result_sha256: Option<&str>,
    ) -> AnalysisRecordVerification {
        let Some(rec) = self
            .analysis_records
            .iter()
            .find(|r| r.analysis_id == analysis_id)
        else {
            return AnalysisRecordVerification {
                analysis_id: analysis_id.to_string(),
                valid: false,
                record_sha256_valid: false,
                project_id_matches: false,
                revision_current: false,
                model_sha256_matches: false,
                result_sha256_matches: false,
                manifest_sha256_matches: false,
                failures: vec![format!(
                    "Analysis record '{}' not found in manifest",
                    analysis_id
                )],
            };
        };

        let mut failures = Vec::new();
        let record_sha256_valid = rec.verify_record_sha256().unwrap_or(false);
        if !record_sha256_valid {
            failures
                .push("Analysis provenance record_sha256 mismatch (tampered record)".to_string());
        }
        let project_id_matches = rec.project_id == self.project_id;
        if !project_id_matches {
            failures.push(format!(
                "Project ID mismatch: record '{}' vs manifest '{}'",
                rec.project_id, self.project_id
            ));
        }
        let revision_current = rec.model_revision == self.project_revision;
        if !revision_current {
            failures.push(format!(
                "Stale revision: analysis belongs to rev {} while manifest is rev {}",
                rec.model_revision, self.project_revision
            ));
        }
        let model_sha256_matches = expected_model_sha256
            .map(|exp| !exp.is_empty() && rec.model_sha256 == exp)
            .unwrap_or(rec.model_sha256 != "UNKNOWN" && !rec.model_sha256.is_empty());
        if !model_sha256_matches {
            failures.push("Model SHA-256 mismatch or missing".to_string());
        }
        let result_sha256_matches = expected_result_sha256
            .map(|exp| !exp.is_empty() && rec.result_bundle_sha256 == exp)
            .unwrap_or(
                rec.result_bundle_sha256 != "UNKNOWN" && !rec.result_bundle_sha256.is_empty(),
            );
        if !result_sha256_matches {
            failures.push("Result bundle SHA-256 mismatch or missing".to_string());
        }
        let expected_man = self.canonical_manifest_sha256().unwrap_or_default();
        let manifest_sha256_matches =
            !expected_man.is_empty() && rec.manifest_sha256 == expected_man;
        if !manifest_sha256_matches {
            failures.push(format!(
                "Manifest SHA-256 mismatch: record '{}' vs manifest '{}'",
                rec.manifest_sha256, expected_man
            ));
        }

        AnalysisRecordVerification {
            analysis_id: analysis_id.to_string(),
            valid: failures.is_empty(),
            record_sha256_valid,
            project_id_matches,
            revision_current,
            model_sha256_matches,
            result_sha256_matches,
            manifest_sha256_matches,
            failures,
        }
    }

    /// Loads an artifact manifest from disk.
    pub fn load_from_file(path: &Path) -> Result<Self, ManifestError> {
        let content = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&content)?)
    }

    /// Saves this manifest atomically (temp write + flush + fsync + atomic rename).
    pub fn save_atomically(&self, path: &Path) -> Result<(), ManifestError> {
        let json = serde_json::to_vec_pretty(self)?;
        crate::security::write_file_atomically(path, &json)?;
        Ok(())
    }

    /// Acquires the workspace manifest advisory lock, reloads `manifest.json`, registers
    /// (or updates) `rel_path`, and atomically commits `manifest.json`.
    /// Returns `Ok(false)` when `manifest.json` does not exist in `workspace`.
    pub fn register_artifact_with_lock(
        workspace: &Path,
        rel_path: &str,
        artifact_type: ArtifactType,
    ) -> Result<bool, ManifestError> {
        let manifest_path = workspace.join("manifest.json");
        if !manifest_path.is_file() {
            return Ok(false);
        }

        let lock_path = workspace.join(".cemp").join("manifest.lock");
        let _lock =
            crate::security::acquire_advisory_lock(&lock_path, std::time::Duration::from_secs(5))
                .map_err(|e| ManifestError::Io(io::Error::other(e)))?;

        if !manifest_path.is_file() {
            return Ok(false);
        }

        let mut manifest = Self::load_from_file(&manifest_path)?;
        manifest.add_artifact_from_file(workspace, rel_path, artifact_type)?;
        manifest.save_atomically(&manifest_path)?;
        Ok(true)
    }

    /// Add an artifact from disk, calculating its real size and SHA-256 hash.
    /// Strictly verifies workspace containment and path safety.
    pub fn add_artifact_from_file(
        &mut self,
        base_dir: &Path,
        rel_path: &str,
        artifact_type: ArtifactType,
    ) -> Result<&ArtifactEntry, ManifestError> {
        let full_path = resolve_safe_workspace_path(base_dir, rel_path)?;

        if !full_path.exists() {
            return Err(ManifestError::ArtifactNotFound(rel_path.to_string()));
        }
        if full_path.is_dir() {
            return Err(ManifestError::IsADirectory(rel_path.to_string()));
        }

        let mut file = File::open(&full_path)?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 8192];
        let mut total_size = 0u64;

        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
            total_size += n as u64;
        }

        let sha256_hex = hex::encode(hasher.finalize());
        let norm_path_str = normalize_rel_path_str(rel_path)?;

        // Remove old entry with same path if present
        self.artifacts.retain(|a| a.path != norm_path_str);

        self.artifacts.push(ArtifactEntry {
            path: norm_path_str,
            artifact_type,
            sha256: sha256_hex,
            size_bytes: total_size,
            stale: false,
            source_revision: self.project_revision,
        });

        Ok(self.artifacts.last().unwrap())
    }

    /// Mark artifacts whose source_revision is older than current project revision as stale.
    pub fn update_stale_flags(&mut self) {
        for artifact in &mut self.artifacts {
            if artifact.source_revision < self.project_revision {
                artifact.stale = true;
            }
        }
    }

    /// Computes deterministic canonical content hash of the manifest.
    /// Excludes non-canonical volatile metadata (such as `created_at`).
    pub fn canonical_hash(&self) -> String {
        #[derive(Serialize)]
        struct CanonicalManifestEntry<'a> {
            path: &'a str,
            artifact_type: ArtifactType,
            sha256: &'a str,
            size_bytes: u64,
            source_revision: u64,
        }

        #[derive(Serialize)]
        struct CanonicalManifest<'a> {
            manifest_version: &'a str,
            project_id: &'a str,
            project_revision: u64,
            artifacts: Vec<CanonicalManifestEntry<'a>>,
        }

        let mut sorted_artifacts = self.artifacts.clone();
        sorted_artifacts.sort_by(|a, b| a.path.cmp(&b.path));

        let canonical = CanonicalManifest {
            manifest_version: &self.manifest_version,
            project_id: &self.project_id,
            project_revision: self.project_revision,
            artifacts: sorted_artifacts
                .iter()
                .map(|a| CanonicalManifestEntry {
                    path: &a.path,
                    artifact_type: a.artifact_type,
                    sha256: &a.sha256,
                    size_bytes: a.size_bytes,
                    source_revision: a.source_revision,
                })
                .collect(),
        };

        let json = serde_json::to_vec(&canonical).unwrap();
        let mut hasher = Sha256::new();
        hasher.update(&json);
        hex::encode(hasher.finalize())
    }

    /// Performs disk verification of all registered artifacts with independent
    /// integrity and freshness tracking.
    pub fn verify_on_disk(&self, base_dir: &Path) -> ManifestVerificationReport {
        let mut items = Vec::new();
        let mut all_valid = true;
        let mut valid_count = 0;
        let mut modified_count = 0;
        let mut missing_count = 0;
        let mut stale_count = 0;

        for artifact in &self.artifacts {
            let freshness = if artifact.stale || artifact.source_revision < self.project_revision {
                stale_count += 1;
                ArtifactFreshness::Stale
            } else {
                ArtifactFreshness::Current
            };

            let path_resolve = resolve_safe_workspace_path(base_dir, &artifact.path);
            let full_path = match path_resolve {
                Ok(p) => p,
                Err(err) => {
                    all_valid = false;
                    items.push(ArtifactVerificationItem {
                        path: artifact.path.clone(),
                        integrity: ArtifactIntegrity::InvalidPath,
                        freshness,
                        is_deliverable: false,
                        expected_sha256: artifact.sha256.clone(),
                        actual_sha256: None,
                        size_bytes: None,
                        error_details: Some(err.to_string()),
                    });
                    continue;
                }
            };

            if !full_path.exists() {
                all_valid = false;
                missing_count += 1;
                items.push(ArtifactVerificationItem {
                    path: artifact.path.clone(),
                    integrity: ArtifactIntegrity::Missing,
                    freshness,
                    is_deliverable: false,
                    expected_sha256: artifact.sha256.clone(),
                    actual_sha256: None,
                    size_bytes: None,
                    error_details: Some("File does not exist on disk".into()),
                });
                continue;
            }

            if full_path.is_dir() {
                all_valid = false;
                items.push(ArtifactVerificationItem {
                    path: artifact.path.clone(),
                    integrity: ArtifactIntegrity::InvalidPath,
                    freshness,
                    is_deliverable: false,
                    expected_sha256: artifact.sha256.clone(),
                    actual_sha256: None,
                    size_bytes: None,
                    error_details: Some("Expected a file but found a directory".into()),
                });
                continue;
            }

            match compute_file_sha256(&full_path) {
                Ok((actual_hash, size)) => {
                    if actual_hash == artifact.sha256 {
                        let is_deliverable = freshness == ArtifactFreshness::Current;
                        if is_deliverable {
                            valid_count += 1;
                        } else {
                            all_valid = false; // Valid hash but stale -> NOT deliverable!
                        }
                        items.push(ArtifactVerificationItem {
                            path: artifact.path.clone(),
                            integrity: ArtifactIntegrity::Valid,
                            freshness,
                            is_deliverable,
                            expected_sha256: artifact.sha256.clone(),
                            actual_sha256: Some(actual_hash),
                            size_bytes: Some(size),
                            error_details: if !is_deliverable {
                                Some("Artifact hash is valid but content is stale (outdated revision)".into())
                            } else {
                                None
                            },
                        });
                    } else {
                        all_valid = false;
                        modified_count += 1;
                        items.push(ArtifactVerificationItem {
                            path: artifact.path.clone(),
                            integrity: ArtifactIntegrity::Modified,
                            freshness,
                            is_deliverable: false,
                            expected_sha256: artifact.sha256.clone(),
                            actual_sha256: Some(actual_hash),
                            size_bytes: Some(size),
                            error_details: Some(
                                "File content on disk does not match manifest SHA-256".into(),
                            ),
                        });
                    }
                }
                Err(err) => {
                    all_valid = false;
                    missing_count += 1;
                    items.push(ArtifactVerificationItem {
                        path: artifact.path.clone(),
                        integrity: ArtifactIntegrity::Missing,
                        freshness,
                        is_deliverable: false,
                        expected_sha256: artifact.sha256.clone(),
                        actual_sha256: None,
                        size_bytes: None,
                        error_details: Some(format!("Could not read artifact: {err}")),
                    });
                }
            }
        }

        ManifestVerificationReport {
            project_id: self.project_id.clone(),
            project_revision: self.project_revision,
            is_all_valid: all_valid,
            total_artifacts: self.artifacts.len(),
            valid_count,
            modified_count,
            missing_count,
            stale_count,
            items,
        }
    }
}

/// Normalizes relative path string, verifying syntax (rejecting absolute and traversal paths).
pub fn normalize_rel_path_str(path_str: &str) -> Result<String, ManifestError> {
    let p = Path::new(path_str);
    let windows_absolute = path_str.starts_with("\\\\")
        || path_str.starts_with("//")
        || path_str.as_bytes().get(1) == Some(&b':');
    if p.is_absolute() || windows_absolute {
        return Err(ManifestError::InvalidPath(
            "Absolute paths forbidden; must be relative to workspace".into(),
        ));
    }
    for component in p.components() {
        match component {
            Component::ParentDir => {
                return Err(ManifestError::InvalidPath(
                    "Path traversal ('..') is strictly forbidden".into(),
                ));
            }
            Component::Prefix(_) => {
                return Err(ManifestError::InvalidPath(
                    "Windows drive/UNC prefix paths forbidden".into(),
                ));
            }
            _ => {}
        }
    }
    let norm = path_str.replace('\\', "/");
    let trimmed = norm.trim_start_matches('/');
    if trimmed.is_empty() {
        return Err(ManifestError::InvalidPath("Empty path forbidden".into()));
    }
    Ok(trimmed.to_string())
}

/// Resolves a relative path within the base directory, ensuring workspace containment.
/// Uses canonical path inspection to detect symlink and Windows junction/reparse point escapes.
pub fn resolve_safe_workspace_path(
    base_dir: &Path,
    rel_path: &str,
) -> Result<PathBuf, ManifestError> {
    let safe_rel = normalize_rel_path_str(rel_path)?;
    let candidate = base_dir.join(&safe_rel);

    // Resolve the nearest existing ancestor as well as existing targets. This catches
    // symlink/junction escapes even when the requested leaf does not exist yet.
    let canonical_base = base_dir.canonicalize().map_err(ManifestError::Io)?;
    if !canonical_base.is_dir() {
        return Err(ManifestError::IsADirectory(format!(
            "Workspace root is not a directory: {}",
            canonical_base.display()
        )));
    }

    let mut ancestor = candidate.as_path();
    while !ancestor.exists() {
        ancestor = ancestor.parent().ok_or_else(|| {
            ManifestError::WorkspaceEscape(format!("Could not resolve ancestor for '{rel_path}'"))
        })?;
    }
    let canonical_ancestor = ancestor.canonicalize().map_err(ManifestError::Io)?;
    if !canonical_ancestor.starts_with(&canonical_base) {
        return Err(ManifestError::WorkspaceEscape(format!(
            "Path '{}' resolves through '{}' outside workspace root '{}'",
            rel_path,
            canonical_ancestor.display(),
            canonical_base.display()
        )));
    }

    // Return the canonical target for existing paths so later file opens do not
    // follow an alias that was resolved during this check.
    if candidate.exists() {
        Ok(candidate.canonicalize().map_err(ManifestError::Io)?)
    } else {
        Ok(candidate)
    }
}

pub fn sanitize_relative_path(path_str: &str) -> Result<PathBuf, ManifestError> {
    let norm = normalize_rel_path_str(path_str)?;
    Ok(PathBuf::from(norm))
}

/// Streams a file at an already validated path. Returns its digest and byte count.
pub fn compute_file_sha256(path: &Path) -> io::Result<(String, u64)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    let mut size = 0u64;

    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        size += n as u64;
    }

    Ok((hex::encode(hasher.finalize()), size))
}
