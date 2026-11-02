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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactType {
    DrawingDxf,
    ScheduleXlsx,
    ModelSdb,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtifactManifest {
    pub manifest_version: String,
    pub project_id: String,
    pub project_revision: u64,
    /// Non-canonical metadata (excluded from deterministic content hash)
    pub created_at: String,
    pub artifacts: Vec<ArtifactEntry>,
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
        }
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

fn compute_file_sha256(path: &Path) -> io::Result<(String, u64)> {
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
