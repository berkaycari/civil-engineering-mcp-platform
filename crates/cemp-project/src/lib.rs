//! # CEMP Project
//!
//! Core engineering project identity, simple revision management, unit system presets,
//! and artifact manifest verification.

pub mod manifest;

pub use manifest::{
    ArtifactEntry, ArtifactFreshness, ArtifactIntegrity, ArtifactManifest, ArtifactType,
    ArtifactVerificationItem, ManifestError, ManifestVerificationReport,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::Path;
use thiserror::Error;

pub const MAX_PROJECT_NAME_LENGTH: usize = 128;

#[derive(Error, Debug)]
pub enum ProjectError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("Project already exists at path: {0}")]
    AlreadyExists(String),
    #[error("Project not found at path: {0}")]
    NotFound(String),
    #[error("Invalid unit preset: {0}")]
    InvalidUnitPreset(String),
    #[error("Invalid project name: {0}")]
    InvalidProjectName(String),
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnitSystemPreset {
    /// Millimeter, Newton, MegaPascal (Standard structural detailing)
    #[default]
    SiMmN,
    /// Meter, Kilonewton, KiloPascal (Standard civil/structural macro analysis)
    SiMKn,
}

impl UnitSystemPreset {
    pub fn parse(s: &str) -> Result<Self, ProjectError> {
        match s {
            "SI_MM_N" => Ok(Self::SiMmN),
            "SI_M_KN" => Ok(Self::SiMKn),
            other => Err(ProjectError::InvalidUnitPreset(format!(
                "Unknown unit preset '{other}'. Supported presets: 'SI_MM_N', 'SI_M_KN'"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SiMmN => "SI_MM_N",
            Self::SiMKn => "SI_M_KN",
        }
    }
}

pub fn validate_project_name(raw: &str) -> Result<String, ProjectError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ProjectError::InvalidProjectName(
            "Project name cannot be empty or whitespace only".into(),
        ));
    }
    let char_count = trimmed.chars().count();
    if char_count > MAX_PROJECT_NAME_LENGTH {
        return Err(ProjectError::InvalidProjectName(format!(
            "Project name exceeds maximum length of {MAX_PROJECT_NAME_LENGTH} characters (found {char_count})"
        )));
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub revision: u64,
    pub unit_system: UnitSystemPreset,
    /// Created timestamp (non-canonical metadata)
    pub created_at: String,
    /// Last updated timestamp (non-canonical metadata)
    pub updated_at: String,
}

impl Project {
    pub fn new(name: impl Into<String>, unit_system: UnitSystemPreset) -> Self {
        let now = chrono::Utc::now().to_rfc3339();
        let short_id = format!(
            "CEMP-{}",
            uuid::Uuid::new_v4().to_string()[..8].to_uppercase()
        );
        Self {
            id: short_id,
            name: name.into(),
            revision: 1,
            unit_system,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    /// Creates a new project in the workspace with atomic creation and rollback protection.
    /// Fails immediately if project or manifest files already exist.
    pub fn create_new_in_workspace(
        workspace: &Path,
        raw_name: &str,
        unit_system: UnitSystemPreset,
    ) -> Result<(Self, ArtifactManifest), ProjectError> {
        let validated_name = validate_project_name(raw_name)?;
        let project = Self::new(validated_name, unit_system);
        let project_path = workspace.join("cemp_project.json");
        let manifest_path = workspace.join("manifest.json");

        if project_path.exists() {
            return Err(ProjectError::AlreadyExists(
                project_path.to_string_lossy().to_string(),
            ));
        }
        if manifest_path.exists() {
            return Err(ProjectError::AlreadyExists(
                manifest_path.to_string_lossy().to_string(),
            ));
        }

        // 1. Create and write cemp_project.json atomically (create_new)
        let project_json = serde_json::to_string_pretty(&project)?;
        let mut proj_file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&project_path)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    ProjectError::AlreadyExists(project_path.to_string_lossy().to_string())
                } else {
                    ProjectError::Io(e)
                }
            })?;
        if let Err(err) = proj_file.write_all(project_json.as_bytes()) {
            drop(proj_file);
            let _ = std::fs::remove_file(&project_path);
            return Err(ProjectError::Io(err));
        }
        drop(proj_file);

        // 2. Create manifest and write manifest.json atomically
        let manifest = ArtifactManifest::new(&project.id, project.revision);
        let manifest_json = match serde_json::to_string_pretty(&manifest) {
            Ok(j) => j,
            Err(err) => {
                let _ = std::fs::remove_file(&project_path);
                return Err(ProjectError::Serialization(err));
            }
        };

        let write_manifest_res = (|| -> Result<(), ProjectError> {
            let mut man_file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&manifest_path)
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        ProjectError::AlreadyExists(manifest_path.to_string_lossy().to_string())
                    } else {
                        ProjectError::Io(e)
                    }
                })?;
            man_file.write_all(manifest_json.as_bytes())?;
            Ok(())
        })();

        if let Err(err) = write_manifest_res {
            let _ = std::fs::remove_file(&manifest_path);
            let _ = std::fs::remove_file(&project_path);
            return Err(err);
        }

        Ok((project, manifest))
    }

    /// Increments the revision and updates timestamp.
    pub fn bump_revision(&mut self) -> u64 {
        self.revision += 1;
        self.updated_at = chrono::Utc::now().to_rfc3339();
        self.revision
    }

    /// Computes deterministic canonical hash of project specification.
    /// Excludes non-canonical volatile timestamps.
    pub fn canonical_hash(&self) -> String {
        #[derive(Serialize)]
        struct CanonicalProject<'a> {
            id: &'a str,
            name: &'a str,
            revision: u64,
            unit_system: UnitSystemPreset,
        }

        let canonical = CanonicalProject {
            id: &self.id,
            name: &self.name,
            revision: self.revision,
            unit_system: self.unit_system,
        };

        let json = serde_json::to_vec(&canonical).unwrap();
        let mut hasher = Sha256::new();
        hasher.update(&json);
        hex::encode(hasher.finalize())
    }

    /// Saves project state to a file.
    pub fn save_to_file(&self, path: &Path) -> Result<(), ProjectError> {
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }

    /// Loads project state from a file.
    pub fn load_from_file(path: &Path) -> Result<Self, ProjectError> {
        if !path.exists() {
            return Err(ProjectError::NotFound(path.to_string_lossy().to_string()));
        }
        let content = fs::read_to_string(path)?;
        let project: Self = serde_json::from_str(&content)?;
        Ok(project)
    }
}
