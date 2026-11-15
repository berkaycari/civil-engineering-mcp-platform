//! # CEMP Project
//!
//! Core engineering project identity, simple revision management, unit system presets,
//! and artifact manifest verification.

pub mod cross_artifact;
pub mod manifest;
pub mod security;

pub use cross_artifact::{
    sha256_workspace_file_safe, CanonicalEntityIdMap, CrossArtifactChainVerificationReport,
    CrossArtifactEntityIdMap, CrossArtifactNode, CrossArtifactProvenanceChain, GenericIdMapEntry,
    CROSS_ARTIFACT_CHAIN_SCHEMA_VERSION,
};
pub use manifest::{
    AnalysisProvenanceRecord, AnalysisRecordVerification, ArtifactEntry, ArtifactFreshness,
    ArtifactIntegrity, ArtifactManifest, ArtifactType, ArtifactVerificationItem,
    LoadingFactorEntry, ManifestError, ManifestVerificationReport, StaleAnalysisNotice,
    ANALYSIS_PROVENANCE_SCHEMA_VERSION, LEGACY_RFEM_PROVENANCE_SCHEMA_VERSION_V1,
};
pub use security::{
    acquire_advisory_lock, constant_time_eq, get_approval_signing_key, hmac_sha256,
    recover_interrupted_write, set_test_approval_signing_key, validate_nonce_format,
    write_file_atomically, write_file_atomically_with_ops, AdvisoryFileLockGuard, ApprovalLedger,
    AtomicFileOps, SignedApprovalToken, SignedApprovalTokenPayload, StandardAtomicFileOps,
    DEFAULT_APPROVAL_TTL_SECONDS, ENV_PLATFORM_APPROVAL_KEY, ENV_RFEM_APPROVAL_KEY,
    MAX_APPROVAL_TTL_SECONDS,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use thiserror::Error;

pub const MAX_PROJECT_NAME_LENGTH: usize = 128;

trait ProjectFileSystem {
    fn create_new(&mut self, path: &Path) -> io::Result<Box<dyn Write>>;
    fn remove_file(&mut self, path: &Path) -> io::Result<()>;
}

struct StdProjectFileSystem;

impl ProjectFileSystem for StdProjectFileSystem {
    fn create_new(&mut self, path: &Path) -> io::Result<Box<dyn Write>> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        Ok(Box::new(file))
    }

    fn remove_file(&mut self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }
}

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
        Self::create_new_in_workspace_with_fs(
            workspace,
            raw_name,
            unit_system,
            &mut StdProjectFileSystem,
        )
    }

    fn create_new_in_workspace_with_fs(
        workspace: &Path,
        raw_name: &str,
        unit_system: UnitSystemPreset,
        file_system: &mut dyn ProjectFileSystem,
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
        let mut proj_file = file_system.create_new(&project_path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                ProjectError::AlreadyExists(project_path.to_string_lossy().to_string())
            } else {
                ProjectError::Io(e)
            }
        })?;
        if let Err(err) = proj_file.write_all(project_json.as_bytes()) {
            drop(proj_file);
            let _ = file_system.remove_file(&project_path);
            return Err(ProjectError::Io(err));
        }
        drop(proj_file);

        // 2. Create manifest and write manifest.json atomically
        let manifest = ArtifactManifest::new(&project.id, project.revision);
        let manifest_json = match serde_json::to_string_pretty(&manifest) {
            Ok(j) => j,
            Err(err) => {
                let _ = file_system.remove_file(&project_path);
                return Err(ProjectError::Serialization(err));
            }
        };

        let mut manifest_owned = false;
        let write_manifest_res = (|| -> Result<(), ProjectError> {
            let mut man_file = file_system.create_new(&manifest_path).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    ProjectError::AlreadyExists(manifest_path.to_string_lossy().to_string())
                } else {
                    ProjectError::Io(e)
                }
            })?;
            manifest_owned = true;
            man_file.write_all(manifest_json.as_bytes())?;
            Ok(())
        })();

        if let Err(err) = write_manifest_res {
            if manifest_owned {
                let _ = file_system.remove_file(&manifest_path);
            }
            let _ = file_system.remove_file(&project_path);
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

    /// Saves project state atomically to a file (temp write + flush + fsync + atomic rename).
    pub fn save_to_file(&self, path: &Path) -> Result<(), ProjectError> {
        let _lock = security::acquire_advisory_lock(
            &path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .join(".cemp")
                .join("project.lock"),
            std::time::Duration::from_secs(5),
        )
        .map_err(|e| ProjectError::Io(io::Error::other(e)))?;
        let json = serde_json::to_string_pretty(self)?;
        security::write_file_atomically(path, json.as_bytes())?;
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

#[cfg(test)]
mod rollback_tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::io::ErrorKind;
    use std::rc::Rc;

    #[derive(Clone, Copy)]
    enum Failure {
        None,
        ManifestAlreadyExists,
        ManifestWrite,
        ManifestWriteAndCleanup,
    }

    #[derive(Clone)]
    struct MemoryWriter {
        files: Rc<RefCell<HashMap<String, Vec<u8>>>>,
        path: String,
        fail_write: bool,
    }

    impl Write for MemoryWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.fail_write {
                return Err(io::Error::other("injected manifest write failure"));
            }
            self.files
                .borrow_mut()
                .get_mut(&self.path)
                .unwrap()
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct MemoryFs {
        files: Rc<RefCell<HashMap<String, Vec<u8>>>>,
        failure: Failure,
    }

    impl MemoryFs {
        fn new(failure: Failure) -> Self {
            Self {
                files: Rc::new(RefCell::new(HashMap::new())),
                failure,
            }
        }
        fn contents(&self, name: &str) -> Option<Vec<u8>> {
            self.files.borrow().get(name).cloned()
        }
    }

    impl ProjectFileSystem for MemoryFs {
        fn create_new(&mut self, path: &Path) -> io::Result<Box<dyn Write>> {
            let key = path.file_name().unwrap().to_string_lossy().into_owned();
            if key == "manifest.json" && matches!(self.failure, Failure::ManifestAlreadyExists) {
                self.files
                    .borrow_mut()
                    .insert(key, b"owned by another process".to_vec());
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    "injected create_new collision",
                ));
            }
            if self.files.borrow().contains_key(&key) {
                return Err(io::Error::new(ErrorKind::AlreadyExists, "already exists"));
            }
            self.files.borrow_mut().insert(key.clone(), Vec::new());
            Ok(Box::new(MemoryWriter {
                files: self.files.clone(),
                path: key.clone(),
                fail_write: key == "manifest.json"
                    && matches!(
                        self.failure,
                        Failure::ManifestWrite | Failure::ManifestWriteAndCleanup
                    ),
            }))
        }
        fn remove_file(&mut self, path: &Path) -> io::Result<()> {
            if matches!(self.failure, Failure::ManifestWriteAndCleanup)
                && path.file_name().is_some_and(|name| name == "manifest.json")
            {
                return Err(io::Error::new(
                    ErrorKind::PermissionDenied,
                    "injected cleanup failure",
                ));
            }
            self.files
                .borrow_mut()
                .remove(&path.file_name().unwrap().to_string_lossy().into_owned());
            Ok(())
        }
    }

    fn create(fs: &mut MemoryFs) -> Result<(Project, ArtifactManifest), ProjectError> {
        Project::create_new_in_workspace_with_fs(
            Path::new("memory"),
            "Test Project",
            UnitSystemPreset::SiMmN,
            fs,
        )
    }

    #[test]
    fn manifest_collision_preserves_other_file_and_rolls_back_owned_project() {
        let mut fs = MemoryFs::new(Failure::ManifestAlreadyExists);
        let error = create(&mut fs).unwrap_err();
        assert!(matches!(error, ProjectError::AlreadyExists(_)));
        assert_eq!(
            fs.contents("manifest.json").unwrap(),
            b"owned by another process"
        );
        assert!(fs.contents("cemp_project.json").is_none());
    }

    #[test]
    fn own_partial_manifest_is_removed_after_write_failure() {
        let mut fs = MemoryFs::new(Failure::ManifestWrite);
        let error = create(&mut fs).unwrap_err();
        assert!(error
            .to_string()
            .contains("injected manifest write failure"));
        assert!(fs.contents("manifest.json").is_none());
        assert!(fs.contents("cemp_project.json").is_none());
    }

    #[test]
    fn cleanup_failure_does_not_replace_original_error() {
        let mut fs = MemoryFs::new(Failure::ManifestWriteAndCleanup);
        let error = create(&mut fs).unwrap_err();
        assert!(error
            .to_string()
            .contains("injected manifest write failure"));
    }

    #[test]
    fn successful_create_still_writes_both_files() {
        let mut fs = MemoryFs::new(Failure::None);
        assert!(create(&mut fs).is_ok());
        assert!(fs.contents("cemp_project.json").is_some());
        assert!(fs.contents("manifest.json").is_some());
    }
}
