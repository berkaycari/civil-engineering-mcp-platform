//! `SAP-H2` — Versioned model files, retained clones, semantic snapshots, result invalidation, and staged publication.

use crate::Sap2000UnitPreset;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Supported SAP2000 file/interchange formats with explicit semantic scope.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000ExchangeFormat {
    Sdb,
    S2kText,
    TabularCsv,
    Dxf,
    Ifc,
}

/// External file dependency referenced by a SAP2000 model (e.g., accelerogram or spectrum file).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000FileDependencyRef {
    pub kind: String,
    pub path: String,
    pub sha256: Option<String>,
    pub present_on_disk: bool,
}

/// Actionable diagnostic error for `SAP-H2` file/revision operations.
#[derive(Error, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Sap2000FileRevisionError {
    #[error("Missing referenced input '{kind}' at '{path}'")]
    MissingReferencedInput { kind: String, path: String },

    #[error("Unknown or unsupported SAP2000 file version '{version}'")]
    UnknownFileVersion { version: String },

    #[error("Stale revision: expected hash '{expected}' but observed '{observed}'")]
    StaleRevision { expected: String, observed: String },

    #[error("Overwrite denied: destination '{destination}' matches source '{source_path}' without explicit overwrite authorization")]
    OverwriteNotAuthorized {
        source_path: String,
        destination: String,
    },

    #[error("Invalid model data: {reason}")]
    InvalidModelData { reason: String },
}

/// Provenance and clone-boundary descriptor for a SAP2000 model file (`SAP-H2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ModelFileRecord {
    pub project_id: String,
    pub revision_id: String,
    pub format: Sap2000ExchangeFormat,
    pub source_path: String,
    pub retained_clone_path: String,
    pub destination_path: String,
    pub overwrite_authorized: bool,
    pub source_build: String,
    pub source_sha256: String,
    pub capabilities: Vec<String>,
    pub external_dependencies: Vec<Sap2000FileDependencyRef>,
}

impl Sap2000ModelFileRecord {
    /// Validates source version, dependency presence, hash shape, and retained-clone separation.
    pub fn validate_open_and_clone(&self) -> Result<(), Sap2000FileRevisionError> {
        let major: u32 = self
            .source_build
            .split('.')
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        if major < 20 {
            return Err(Sap2000FileRevisionError::UnknownFileVersion {
                version: self.source_build.clone(),
            });
        }
        if self.source_sha256.len() != 64 {
            return Err(Sap2000FileRevisionError::InvalidModelData {
                reason: "source_sha256 must be a 64-character hex digest".to_string(),
            });
        }
        if self
            .retained_clone_path
            .eq_ignore_ascii_case(&self.source_path)
        {
            return Err(Sap2000FileRevisionError::OverwriteNotAuthorized {
                source_path: self.source_path.clone(),
                destination: self.retained_clone_path.clone(),
            });
        }
        if self
            .destination_path
            .eq_ignore_ascii_case(&self.source_path)
            && !self.overwrite_authorized
        {
            return Err(Sap2000FileRevisionError::OverwriteNotAuthorized {
                source_path: self.source_path.clone(),
                destination: self.destination_path.clone(),
            });
        }
        for dep in &self.external_dependencies {
            if !dep.present_on_disk {
                return Err(Sap2000FileRevisionError::MissingReferencedInput {
                    kind: dep.kind.clone(),
                    path: dep.path.clone(),
                });
            }
        }
        Ok(())
    }
}

/// Documented fidelity and expected omissions for a SAP2000 interchange route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000InterchangeBoundary {
    pub format: Sap2000ExchangeFormat,
    pub supported_level: String,
    pub roundtrip_verified: bool,
    pub expected_omissions: Vec<String>,
}

/// Returns the documented `SAP-H2` interchange contract for a format.
pub fn assess_interchange_route(format: Sap2000ExchangeFormat) -> Sap2000InterchangeBoundary {
    match format {
        Sap2000ExchangeFormat::Sdb => Sap2000InterchangeBoundary {
            format,
            supported_level: "FullNativeBinary".to_string(),
            roundtrip_verified: true,
            expected_omissions: Vec::new(),
        },
        Sap2000ExchangeFormat::S2kText => Sap2000InterchangeBoundary {
            format,
            supported_level: "VerifiedTextTableRoute".to_string(),
            roundtrip_verified: true,
            expected_omissions: vec![
                "Cached solver result binaries are not embedded in .s2k and must be rerun"
                    .to_string(),
            ],
        },
        Sap2000ExchangeFormat::TabularCsv => Sap2000InterchangeBoundary {
            format,
            supported_level: "ScopedAllowlistedTables".to_string(),
            roundtrip_verified: true,
            expected_omissions: vec![
                "Non-allowlisted GUI preferences and display settings remain outside tabular scope"
                    .to_string(),
            ],
        },
        Sap2000ExchangeFormat::Dxf => Sap2000InterchangeBoundary {
            format,
            supported_level: "GeometryCenterlineOnly".to_string(),
            roundtrip_verified: false,
            expected_omissions: vec![
                "Materials, section properties, releases, loads, and analysis cases are omitted in DXF"
                    .to_string(),
            ],
        },
        Sap2000ExchangeFormat::Ifc => Sap2000InterchangeBoundary {
            format,
            supported_level: "StructuralViewExchangePartial".to_string(),
            roundtrip_verified: false,
            expected_omissions: vec![
                "SAP2000-specific nonlinear hinges, staged definitions, and solver tolerances are omitted in IFC"
                    .to_string(),
            ],
        },
    }
}

/// Semantic snapshot of a SAP2000 model across object families, loads, meshes, and unmanaged tables.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SemanticSnapshot {
    pub project_id: String,
    pub revision_id: String,
    pub source_sha256: String,
    pub unit_preset: Sap2000UnitPreset,
    pub joint_coords: BTreeMap<String, [f64; 3]>,
    pub frame_assignments: BTreeMap<String, String>,
    pub area_assignments: BTreeMap<String, String>,
    pub load_assignments: BTreeMap<String, String>,
    pub table_revisions: BTreeMap<String, String>,
    pub mesh_signature: String,
    pub unmanaged_attributes: BTreeMap<String, String>,
    pub existing_result_cases: Vec<String>,
}

/// Semantic diff between two [`Sap2000SemanticSnapshot`] states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SnapshotDiff {
    pub units_changed: bool,
    pub mesh_changed: bool,
    pub added_joints: Vec<String>,
    pub removed_joints: Vec<String>,
    pub modified_joints: Vec<String>,
    pub changed_frames: Vec<String>,
    pub changed_areas: Vec<String>,
    pub changed_loads: Vec<String>,
    pub changed_tables: Vec<String>,
    pub changed_unmanaged_attributes: Vec<String>,
    pub semantic_changes_detected: bool,
}

/// Result invalidation report emitted when model edits invalidate prior solver results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResultInvalidationReport {
    pub results_invalidated: bool,
    pub invalidated_cases: Vec<String>,
    pub invalidation_reasons: Vec<String>,
    pub preserved_prior_provenance_sha256: Option<String>,
}

/// Computes a deterministic semantic diff and solver-result invalidation report (`SAP-H2`).
pub fn diff_sap2000_snapshots(
    before: &Sap2000SemanticSnapshot,
    after: &Sap2000SemanticSnapshot,
) -> Result<(Sap2000SnapshotDiff, ResultInvalidationReport), Sap2000FileRevisionError> {
    for (name, xyz) in before.joint_coords.iter().chain(after.joint_coords.iter()) {
        if xyz.iter().any(|v| !v.is_finite()) {
            return Err(Sap2000FileRevisionError::InvalidModelData {
                reason: format!("Joint '{name}' has non-finite coordinates"),
            });
        }
    }

    let units_changed = before.unit_preset != after.unit_preset;
    let mesh_changed = before.mesh_signature != after.mesh_signature;

    let mut added_joints = Vec::new();
    let mut removed_joints = Vec::new();
    let mut modified_joints = Vec::new();

    for (k, v_after) in &after.joint_coords {
        match before.joint_coords.get(k) {
            None => added_joints.push(k.clone()),
            Some(v_before) => {
                let moved = v_before
                    .iter()
                    .zip(v_after.iter())
                    .any(|(a, b)| (a - b).abs() > 1e-9);
                if moved {
                    modified_joints.push(k.clone());
                }
            }
        }
    }
    for k in before.joint_coords.keys() {
        if !after.joint_coords.contains_key(k) {
            removed_joints.push(k.clone());
        }
    }

    let changed_frames = diff_string_maps(&before.frame_assignments, &after.frame_assignments);
    let changed_areas = diff_string_maps(&before.area_assignments, &after.area_assignments);
    let changed_loads = diff_string_maps(&before.load_assignments, &after.load_assignments);
    let changed_tables = diff_string_maps(&before.table_revisions, &after.table_revisions);
    let changed_unmanaged_attributes =
        diff_string_maps(&before.unmanaged_attributes, &after.unmanaged_attributes);

    let semantic_changes_detected = units_changed
        || mesh_changed
        || !added_joints.is_empty()
        || !removed_joints.is_empty()
        || !modified_joints.is_empty()
        || !changed_frames.is_empty()
        || !changed_areas.is_empty()
        || !changed_loads.is_empty()
        || !changed_tables.is_empty()
        || !changed_unmanaged_attributes.is_empty();

    let mut invalidation_reasons = Vec::new();
    if units_changed {
        invalidation_reasons.push("model unit preset changed".to_string());
    }
    if mesh_changed {
        invalidation_reasons.push("analysis mesh signature changed".to_string());
    }
    if !added_joints.is_empty() || !removed_joints.is_empty() || !modified_joints.is_empty() {
        invalidation_reasons.push("joint geometry modified".to_string());
    }
    if !changed_frames.is_empty() || !changed_areas.is_empty() {
        invalidation_reasons.push("frame or area assignments modified".to_string());
    }
    if !changed_loads.is_empty() {
        invalidation_reasons.push("load definitions or assignments modified".to_string());
    }

    let results_invalidated =
        !invalidation_reasons.is_empty() && !before.existing_result_cases.is_empty();
    let invalidated_cases = if results_invalidated {
        before.existing_result_cases.clone()
    } else {
        Vec::new()
    };

    let diff = Sap2000SnapshotDiff {
        units_changed,
        mesh_changed,
        added_joints,
        removed_joints,
        modified_joints,
        changed_frames,
        changed_areas,
        changed_loads,
        changed_tables,
        changed_unmanaged_attributes,
        semantic_changes_detected,
    };

    let invalidation = ResultInvalidationReport {
        results_invalidated,
        invalidated_cases,
        invalidation_reasons,
        preserved_prior_provenance_sha256: Some(before.source_sha256.clone()),
    };

    Ok((diff, invalidation))
}

fn diff_string_maps(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<String> {
    let mut keys = BTreeSet::new();
    keys.extend(a.keys().cloned());
    keys.extend(b.keys().cloned());
    keys.into_iter().filter(|k| a.get(k) != b.get(k)).collect()
}

/// Recoverable publication lifecycle state for staged SAP2000 workspace writes (`SAP-H2`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum StagedPublicationState {
    Initialized,
    StagedInWorkspace,
    InputHashVerified,
    PublishedWithManifest,
    RolledBack,
}

/// Workspace publication state machine guaranteeing hash stability and bounded cleanup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StagedPublicationStateMachine {
    pub operation_id: String,
    pub expected_input_sha256: String,
    pub staged_artifact_path: String,
    pub destination_path: String,
    pub manifest_entry_id: Option<String>,
    pub state: StagedPublicationState,
    pub cleanup_paths: Vec<String>,
}

impl StagedPublicationStateMachine {
    /// Creates a new staged publication tracker.
    pub fn new(
        operation_id: impl Into<String>,
        expected_input_sha256: impl Into<String>,
        staged_artifact_path: impl Into<String>,
        destination_path: impl Into<String>,
    ) -> Self {
        Self {
            operation_id: operation_id.into(),
            expected_input_sha256: expected_input_sha256.into(),
            staged_artifact_path: staged_artifact_path.into(),
            destination_path: destination_path.into(),
            manifest_entry_id: None,
            state: StagedPublicationState::Initialized,
            cleanup_paths: Vec::new(),
        }
    }

    /// Transitions through staging and verifies input hash stability before publication.
    pub fn stage_and_verify_input(
        &mut self,
        observed_input_sha256: &str,
        temp_files: Vec<String>,
    ) -> Result<(), Sap2000FileRevisionError> {
        self.cleanup_paths = temp_files;
        self.state = StagedPublicationState::StagedInWorkspace;
        if observed_input_sha256 != self.expected_input_sha256 {
            self.state = StagedPublicationState::RolledBack;
            return Err(Sap2000FileRevisionError::StaleRevision {
                expected: self.expected_input_sha256.clone(),
                observed: observed_input_sha256.to_string(),
            });
        }
        self.state = StagedPublicationState::InputHashVerified;
        Ok(())
    }

    /// Commits staged publication into the manifest after input verification.
    pub fn publish(
        &mut self,
        manifest_entry_id: impl Into<String>,
    ) -> Result<(), Sap2000FileRevisionError> {
        if self.state != StagedPublicationState::InputHashVerified {
            return Err(Sap2000FileRevisionError::InvalidModelData {
                reason: format!(
                    "Cannot publish operation '{}' from state {:?}",
                    self.operation_id, self.state
                ),
            });
        }
        self.manifest_entry_id = Some(manifest_entry_id.into());
        self.state = StagedPublicationState::PublishedWithManifest;
        Ok(())
    }

    /// Marks publication rolled back while retaining bounded cleanup path inventory.
    pub fn rollback(&mut self) {
        self.state = StagedPublicationState::RolledBack;
        self.manifest_entry_id = None;
    }
}
