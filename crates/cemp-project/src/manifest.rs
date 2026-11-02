//! Artifact Manifest management and SHA-256 verification.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ManifestError {
    #[error("I/O error during artifact verification: {0}")]
    Io(#[from] io::Error),
    #[error("Path traversal detected or absolute path forbidden: {0}")]
    InvalidPath(String),
    #[error("Artifact not found: {0}")]
    ArtifactNotFound(String),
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
    /// Relative path within the workspace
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerificationStatus {
    Valid,
    Modified {
        expected_sha256: String,
        actual_sha256: String,
    },
    Missing,
    InvalidPath(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactVerificationItem {
    pub path: String,
    pub status: VerificationStatus,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestVerificationReport {
    pub project_id: String,
    pub project_revision: u64,
    pub is_all_valid: bool,
    pub items: Vec<ArtifactVerificationItem>,
}

impl ArtifactManifest {
    pub fn new(project_id: impl Into<String>, project_revision: u64) -> Self {
        Self {
            manifest_version: "1.0.0".to_string(),
            project_id: project_id.into(),
            project_revision,
            created_at: chrono::Utc::now().to_rfc3339(),
            artifacts: Vec::new(),
        }
    }

    /// Add an artifact from disk, calculating its real size and SHA-256 hash.
    pub fn add_artifact_from_file(
        &mut self,
        base_dir: &Path,
        rel_path: &str,
        artifact_type: ArtifactType,
    ) -> Result<&ArtifactEntry, ManifestError> {
        let safe_path = sanitize_relative_path(rel_path)?;
        let full_path = base_dir.join(&safe_path);

        if !full_path.exists() {
            return Err(ManifestError::ArtifactNotFound(
                safe_path.to_string_lossy().to_string(),
            ));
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
        let norm_path_str = safe_path.to_string_lossy().replace('\\', "/");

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

    /// Performs real disk verification of all registered artifacts.
    pub fn verify_on_disk(&self, base_dir: &Path) -> ManifestVerificationReport {
        let mut items = Vec::new();
        let mut all_valid = true;

        for artifact in &self.artifacts {
            let path_result = sanitize_relative_path(&artifact.path);
            let safe_path = match path_result {
                Ok(p) => p,
                Err(e) => {
                    all_valid = false;
                    items.push(ArtifactVerificationItem {
                        path: artifact.path.clone(),
                        status: VerificationStatus::InvalidPath(e.to_string()),
                        size_bytes: None,
                    });
                    continue;
                }
            };

            let full_path = base_dir.join(&safe_path);
            if !full_path.exists() {
                all_valid = false;
                items.push(ArtifactVerificationItem {
                    path: artifact.path.clone(),
                    status: VerificationStatus::Missing,
                    size_bytes: None,
                });
                continue;
            }

            match compute_file_sha256(&full_path) {
                Ok((actual_hash, size)) => {
                    if actual_hash == artifact.sha256 {
                        items.push(ArtifactVerificationItem {
                            path: artifact.path.clone(),
                            status: VerificationStatus::Valid,
                            size_bytes: Some(size),
                        });
                    } else {
                        all_valid = false;
                        items.push(ArtifactVerificationItem {
                            path: artifact.path.clone(),
                            status: VerificationStatus::Modified {
                                expected_sha256: artifact.sha256.clone(),
                                actual_sha256: actual_hash,
                            },
                            size_bytes: Some(size),
                        });
                    }
                }
                Err(_) => {
                    all_valid = false;
                    items.push(ArtifactVerificationItem {
                        path: artifact.path.clone(),
                        status: VerificationStatus::Missing,
                        size_bytes: None,
                    });
                }
            }
        }

        ManifestVerificationReport {
            project_id: self.project_id.clone(),
            project_revision: self.project_revision,
            is_all_valid: all_valid,
            items,
        }
    }
}

pub fn sanitize_relative_path(path_str: &str) -> Result<PathBuf, ManifestError> {
    let p = Path::new(path_str);
    if p.is_absolute() {
        return Err(ManifestError::InvalidPath(
            "Absolute paths forbidden; must be relative to workspace".into(),
        ));
    }
    for component in p.components() {
        if matches!(component, std::path::Component::ParentDir) {
            return Err(ManifestError::InvalidPath(
                "Path traversal ('..') is strictly forbidden".into(),
            ));
        }
    }
    Ok(p.to_path_buf())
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
