//! Vendor-neutral cross-artifact entity ID mapping and provenance DAG abstractions (`CORE-001`, `CORE-004`).
//!
//! Reusable across DASK, RFEM, AutoCAD, Excel, Primavera, SAP2000, and scientific Python workflows
//! without coupling core project identity to any single application format or competition schema.

use crate::manifest::{
    normalize_rel_path_str, resolve_safe_workspace_path, ArtifactManifest, ArtifactType,
    ManifestError,
};
use crate::Project;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const CROSS_ARTIFACT_CHAIN_SCHEMA_VERSION: &str = "cemp.cross_artifact.provenance_chain.v1";

/// Deterministic bidirectional ID entry mapping an external string ID in domain namespace `K`
/// to a canonical sequential `u32` identifier (`1..=N`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenericIdMapEntry<K> {
    pub kind: K,
    pub external_id: String,
    pub cemp_id: u32,
}

/// Collision-free, deterministic, reversible 1-to-1 registry between external string IDs and
/// sequential `u32` identifiers (`1..=N`) grouped by domain entity namespace `K`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossArtifactEntityIdMap<K: Ord + Clone> {
    entries: Vec<GenericIdMapEntry<K>>,
    #[serde(skip)]
    forward: BTreeMap<(K, String), u32>,
    #[serde(skip)]
    reverse: BTreeMap<(K, u32), String>,
}

impl<K: Ord + Clone> Default for CrossArtifactEntityIdMap<K> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            forward: BTreeMap::new(),
            reverse: BTreeMap::new(),
        }
    }
}

/// Convenience vendor-neutral entity ID map keyed by string entity namespace labels.
pub type CanonicalEntityIdMap = CrossArtifactEntityIdMap<String>;

impl<K> CrossArtifactEntityIdMap<K>
where
    K: Ord + Clone + Serialize + DeserializeOwned + std::fmt::Debug,
{
    /// Builds a deterministic map from collected `(kind, external_ids)` buckets.
    ///
    /// Rejects empty/whitespace identifiers, explicit duplicates within the same `(kind, external_id)`
    /// or across buckets when already normalized, and `u32` overflow.
    pub fn build(buckets: Vec<(K, Vec<String>)>) -> Result<Self, ManifestError> {
        let mut by_kind: BTreeMap<K, Vec<String>> = BTreeMap::new();
        for (kind, ids) in buckets {
            by_kind.entry(kind).or_default().extend(ids);
        }

        let mut forward = BTreeMap::new();
        let mut reverse = BTreeMap::new();
        let mut entries = Vec::new();

        for (kind, mut ids) in by_kind {
            ids.sort();
            ids.dedup();
            for (idx, external_id) in ids.into_iter().enumerate() {
                if external_id.trim().is_empty() {
                    return Err(ManifestError::InvalidPath(format!(
                        "Empty external_id in entity map bucket '{kind:?}'"
                    )));
                }
                let next_num = u32::try_from(idx + 1).map_err(|_| {
                    ManifestError::InvalidPath(format!(
                        "u32 identifier overflow in entity map bucket '{kind:?}'"
                    ))
                })?;
                if forward
                    .insert((kind.clone(), external_id.clone()), next_num)
                    .is_some()
                {
                    return Err(ManifestError::InvalidPath(format!(
                        "Duplicate external_id '{}' in bucket '{kind:?}'",
                        external_id
                    )));
                }
                reverse.insert((kind.clone(), next_num), external_id.clone());
                entries.push(GenericIdMapEntry {
                    kind: kind.clone(),
                    external_id,
                    cemp_id: next_num,
                });
            }
        }

        Ok(Self {
            entries,
            forward,
            reverse,
        })
    }

    /// Rebuilds fast forward/reverse indices after deserialization, rejecting duplicates.
    pub fn reindex(&mut self) -> Result<(), ManifestError> {
        self.forward.clear();
        self.reverse.clear();
        for entry in &self.entries {
            if entry.external_id.trim().is_empty() || entry.cemp_id == 0 {
                return Err(ManifestError::InvalidPath(format!(
                    "Invalid entity ID map entry for bucket '{:?}'",
                    entry.kind
                )));
            }
            if self
                .forward
                .insert(
                    (entry.kind.clone(), entry.external_id.clone()),
                    entry.cemp_id,
                )
                .is_some()
            {
                return Err(ManifestError::InvalidPath(format!(
                    "Duplicate external_id '{}' in bucket '{:?}'",
                    entry.external_id, entry.kind
                )));
            }
            if self
                .reverse
                .insert(
                    (entry.kind.clone(), entry.cemp_id),
                    entry.external_id.clone(),
                )
                .is_some()
            {
                return Err(ManifestError::InvalidPath(format!(
                    "Duplicate cemp_id {} in bucket '{:?}'",
                    entry.cemp_id, entry.kind
                )));
            }
        }
        Ok(())
    }

    pub fn get_cemp_id(&self, kind: &K, external_id: &str) -> Option<u32> {
        self.forward
            .get(&(kind.clone(), external_id.to_string()))
            .copied()
            .or_else(|| {
                self.entries
                    .iter()
                    .find(|e| &e.kind == kind && e.external_id == external_id)
                    .map(|e| e.cemp_id)
            })
    }

    pub fn get_external_id(&self, kind: &K, cemp_id: u32) -> Option<&str> {
        self.reverse
            .get(&(kind.clone(), cemp_id))
            .map(String::as_str)
            .or_else(|| {
                self.entries
                    .iter()
                    .find(|e| &e.kind == kind && e.cemp_id == cemp_id)
                    .map(|e| e.external_id.as_str())
            })
    }

    pub fn entries(&self) -> &[GenericIdMapEntry<K>] {
        &self.entries
    }

    /// Returns a new deterministic map extending `self` with additional `(kind, ids)` buckets.
    pub fn with_additional_buckets(
        &self,
        extra: Vec<(K, Vec<String>)>,
    ) -> Result<Self, ManifestError> {
        let mut by_kind: BTreeMap<K, Vec<String>> = BTreeMap::new();
        for entry in &self.entries {
            by_kind
                .entry(entry.kind.clone())
                .or_default()
                .push(entry.external_id.clone());
        }
        for (kind, ids) in extra {
            by_kind.entry(kind).or_default().extend(ids);
        }
        Self::build(by_kind.into_iter().collect())
    }

    /// Computes canonical SHA-256 digest over ordered map entries.
    pub fn canonical_sha256(&self) -> Result<String, ManifestError> {
        let json = serde_json::to_vec(&self.entries)?;
        Ok(hex::encode(Sha256::digest(&json)))
    }
}

/// Computes canonical SHA-256 of a workspace-contained non-empty regular file, returning
/// `(normalized_relative_path, sha256_hex)`.
pub fn sha256_workspace_file_safe(
    workspace: &Path,
    rel_path: &str,
) -> Result<(String, String), ManifestError> {
    let norm = normalize_rel_path_str(rel_path)?;
    let abs = resolve_safe_workspace_path(workspace, &norm)?;
    let meta = fs::symlink_metadata(&abs)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(ManifestError::InvalidPath(format!(
            "Artifact path '{}' must resolve to a regular non-symlink file",
            norm
        )));
    }
    let (digest, size) = crate::manifest::compute_file_sha256(&abs)?;
    if size == 0 {
        return Err(ManifestError::InvalidPath(format!(
            "Artifact file '{}' is empty",
            norm
        )));
    }
    Ok((norm, digest))
}

/// A typed node in a cross-artifact project provenance graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossArtifactNode {
    /// Logical workflow role (e.g. "source_model", "structural_model", "schedule_xlsx", "analysis_results").
    pub role: String,
    pub artifact_type: ArtifactType,
    pub rel_path: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parent_roles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<u64>,
}

/// Vendor-neutral cryptographic cross-artifact provenance chain bound to a single project revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossArtifactProvenanceChain {
    pub schema_version: String,
    pub project_id: String,
    pub project_revision: u64,
    pub manifest_canonical_hash: String,
    pub nodes: Vec<CrossArtifactNode>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
}

/// Outcome of verifying a `CrossArtifactProvenanceChain` against workspace files, `Project`, and `ArtifactManifest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossArtifactChainVerificationReport {
    pub all_valid: bool,
    pub project_id: String,
    pub project_revision: u64,
    pub manifest_all_valid: bool,
    pub checks_passed: Vec<String>,
    pub failures: Vec<String>,
}

impl CrossArtifactProvenanceChain {
    pub fn new(
        project: &Project,
        manifest: &ArtifactManifest,
        nodes: Vec<CrossArtifactNode>,
        metadata: BTreeMap<String, String>,
    ) -> Self {
        Self {
            schema_version: CROSS_ARTIFACT_CHAIN_SCHEMA_VERSION.to_string(),
            project_id: project.id.clone(),
            project_revision: project.revision,
            manifest_canonical_hash: manifest.canonical_hash(),
            nodes,
            metadata,
        }
    }

    /// Computes canonical SHA-256 of the provenance chain payload.
    pub fn canonical_sha256(&self) -> Result<String, ManifestError> {
        let bytes = serde_json::to_vec(self)?;
        Ok(hex::encode(Sha256::digest(&bytes)))
    }

    /// Registers every node's workspace file into `manifest` after validating safe paths and DAG integrity.
    pub fn register_all_in_manifest(
        &self,
        workspace: &Path,
        manifest: &mut ArtifactManifest,
    ) -> Result<(), ManifestError> {
        self.validate_dag()?;
        for node in &self.nodes {
            let (norm, sha) = sha256_workspace_file_safe(workspace, &node.rel_path)?;
            if sha != node.sha256 {
                return Err(ManifestError::IntegrityMismatch(format!(
                    "Provenance node '{}' ({}) expected sha256 '{}' != disk sha256 '{}'",
                    node.role, norm, node.sha256, sha
                )));
            }
            manifest.add_artifact_from_file(workspace, &norm, node.artifact_type)?;
        }
        Ok(())
    }

    /// Validates unique role names, valid parent references, and acyclicity.
    pub fn validate_dag(&self) -> Result<(), ManifestError> {
        let mut by_role = BTreeMap::new();
        for node in &self.nodes {
            if node.role.trim().is_empty() {
                return Err(ManifestError::InvalidPath(
                    "CrossArtifactNode role cannot be empty".into(),
                ));
            }
            if by_role.insert(node.role.as_str(), node).is_some() {
                return Err(ManifestError::InvalidPath(format!(
                    "Duplicate cross-artifact role '{}'",
                    node.role
                )));
            }
        }

        // Cycle & parent existence check via 3-color DFS (0=unvisited, 1=visiting, 2=visited)
        let mut state: BTreeMap<&str, u8> = BTreeMap::new();
        fn visit<'a>(
            role: &'a str,
            by_role: &BTreeMap<&'a str, &'a CrossArtifactNode>,
            state: &mut BTreeMap<&'a str, u8>,
        ) -> Result<(), ManifestError> {
            match state.get(role).copied().unwrap_or(0) {
                2 => return Ok(()),
                1 => {
                    return Err(ManifestError::IntegrityMismatch(format!(
                        "Cyclic parent dependency detected at provenance role '{}'",
                        role
                    )))
                }
                _ => {}
            }
            let node = by_role.get(role).ok_or_else(|| {
                ManifestError::IntegrityMismatch(format!(
                    "Missing referenced provenance parent role '{}'",
                    role
                ))
            })?;
            state.insert(role, 1);
            for p in &node.parent_roles {
                if !by_role.contains_key(p.as_str()) {
                    return Err(ManifestError::IntegrityMismatch(format!(
                        "Provenance role '{}' references unknown parent role '{}'",
                        role, p
                    )));
                }
                visit(p.as_str(), by_role, state)?;
            }
            state.insert(role, 2);
            Ok(())
        }

        for role in by_role.keys().copied() {
            visit(role, &by_role, &mut state)?;
        }
        Ok(())
    }

    /// Performs fail-closed verification across `project`, `manifest`, DAG structure, and on-disk hashes.
    pub fn verify_on_disk(
        &self,
        workspace: &Path,
        project: &Project,
        manifest: &ArtifactManifest,
    ) -> CrossArtifactChainVerificationReport {
        let mut checks_passed = Vec::new();
        let mut failures = Vec::new();

        if self.project_id != project.id || self.project_revision != project.revision {
            failures.push(format!(
                "Provenance chain ({}, rev {}) does not match project ({}, rev {})",
                self.project_id, self.project_revision, project.id, project.revision
            ));
        } else {
            checks_passed.push("project_identity_and_revision_match".into());
        }

        if manifest.project_id != project.id || manifest.project_revision != project.revision {
            failures.push(format!(
                "Manifest ({}, rev {}) does not match project ({}, rev {})",
                manifest.project_id, manifest.project_revision, project.id, project.revision
            ));
        } else {
            checks_passed.push("manifest_project_binding_match".into());
        }

        if manifest.canonical_hash() != self.manifest_canonical_hash {
            failures.push(format!(
                "Manifest canonical hash drifted: recorded '{}' vs current '{}'",
                self.manifest_canonical_hash,
                manifest.canonical_hash()
            ));
        } else {
            checks_passed.push("manifest_canonical_hash_match".into());
        }

        let man_report = manifest.verify_on_disk(workspace);
        if !man_report.is_all_valid {
            failures.push(format!(
                "Manifest on-disk verification failed: valid={}, modified={}, missing={}, stale={}",
                man_report.valid_count,
                man_report.modified_count,
                man_report.missing_count,
                man_report.stale_count
            ));
        } else {
            checks_passed.push("manifest_on_disk_sha256_and_freshness_valid".into());
        }

        match self.validate_dag() {
            Ok(()) => checks_passed.push("provenance_dag_acyclic_and_complete".into()),
            Err(e) => failures.push(e.to_string()),
        }

        let mut seen_roles = BTreeSet::new();
        for node in &self.nodes {
            if !seen_roles.insert(node.role.as_str()) {
                continue;
            }
            if let Some(rev) = node.source_revision {
                if rev != project.revision {
                    failures.push(format!(
                        "Artifact '{}' ({}) belongs to stale revision {} != current revision {}",
                        node.role, node.rel_path, rev, project.revision
                    ));
                }
            }
            match sha256_workspace_file_safe(workspace, &node.rel_path) {
                Ok((norm, actual_sha)) => {
                    if actual_sha != node.sha256 {
                        failures.push(format!(
                            "Artifact '{}' ({}) SHA-256 mismatch: expected '{}' vs actual '{}'",
                            node.role, norm, node.sha256, actual_sha
                        ));
                    } else if !manifest.artifacts.iter().any(|a| {
                        a.path == norm
                            && a.artifact_type == node.artifact_type
                            && a.sha256 == actual_sha
                    }) {
                        failures.push(format!(
                            "Artifact '{}' ({}) missing matching manifest entry for type {:?} and hash",
                            node.role, norm, node.artifact_type
                        ));
                    } else {
                        checks_passed.push(format!("artifact_verified:{}", node.role));
                    }
                }
                Err(e) => {
                    failures.push(format!("Artifact '{}' check failed: {}", node.role, e));
                }
            }
        }

        CrossArtifactChainVerificationReport {
            all_valid: failures.is_empty(),
            project_id: project.id.clone(),
            project_revision: project.revision,
            manifest_all_valid: man_report.is_all_valid,
            checks_passed,
            failures,
        }
    }
}
