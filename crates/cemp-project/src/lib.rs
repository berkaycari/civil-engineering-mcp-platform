//! # CEMP Project
//!
//! Core engineering project identity, simple revision management, unit system presets,
//! and artifact manifest verification.

pub mod manifest;

pub use manifest::{ArtifactEntry, ArtifactManifest, ArtifactType, ManifestVerificationReport};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use thiserror::Error;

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
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnitSystemPreset {
    /// Millimeter, Newton, MegaPascal (Standard structural detailing)
    #[default]
    SiMmN,
    /// Meter, Kilonewton, KiloPascal (Standard civil/structural macro analysis)
    SiMKn,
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
