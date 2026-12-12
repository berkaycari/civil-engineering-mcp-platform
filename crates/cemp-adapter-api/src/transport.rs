//! Host-side Integrity-Verified Artifact-File Reference Transport (`DASK-002`, `cemp.worker.ipc` v1.1).
//!
//! Enables bounded NDJSON stdio control frames (keeping frames <= 1 MiB) while transferring
//! multi-megabyte engineering payloads (>= 5 MiB) via workspace-contained, SHA-256 and
//! byte-length verified temporary staging files.

use crate::protocol::{
    validate_identifier, validate_safe_relative_artifact_path, ArtifactFileRef,
    ArtifactTransportDirection, AuthorizedOutputSlot, DEFAULT_MAX_TRANSPORT_ARTIFACT_BYTES,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};
use thiserror::Error;

/// Configuration governing host-managed artifact file staging and size ceilings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactStagingConfig {
    /// Maximum size in bytes permitted for a single staged input or verified output artifact.
    pub max_artifact_bytes: u64,
    /// Threshold above which callers are encouraged to use file-ref transport rather than inline JSON.
    pub inline_offload_threshold_bytes: usize,
    /// Optional retention age used by stale staging cleanup.
    pub stale_max_age: Duration,
}

impl Default for ArtifactStagingConfig {
    fn default() -> Self {
        Self {
            max_artifact_bytes: DEFAULT_MAX_TRANSPORT_ARTIFACT_BYTES,
            inline_offload_threshold_bytes: 512 * 1024,
            stale_max_age: Duration::from_secs(3600),
        }
    }
}

/// Explicit security and integrity errors raised during artifact file staging or readback.
#[derive(Error, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactTransportError {
    #[error("Invalid staging root '{path}': {reason}")]
    InvalidStagingRoot { path: String, reason: String },

    #[error(
        "Artifact path '{path}' violates workspace containment or uses symlink/junction: {reason}"
    )]
    ContainmentViolation { path: String, reason: String },

    #[error("Artifact '{artifact_id}' failed protocol/binding validation: {reason}")]
    BindingViolation { artifact_id: String, reason: String },

    #[error("Artifact '{artifact_id}' size {actual_bytes} exceeds limit {limit_bytes} bytes")]
    SizeLimitExceeded {
        artifact_id: String,
        actual_bytes: u64,
        limit_bytes: u64,
    },

    #[error(
        "Artifact '{artifact_id}' integrity mismatch ({field}): expected '{expected}', actual '{actual}'"
    )]
    IntegrityMismatch {
        artifact_id: String,
        field: String,
        expected: String,
        actual: String,
    },

    #[error("Artifact '{artifact_id}' was not produced as an authorized regular file: {reason}")]
    InvalidArtifactFile { artifact_id: String, reason: String },

    #[error("Artifact transport I/O failure for '{path}': {reason}")]
    Io { path: String, reason: String },
}

/// Ensures `path` contains no `..`, prefixes outside root, and NO symlink/junction at any
/// existing component from `root_canon` through `rel` (even before the final file exists).
fn resolve_contained_no_symlink(
    root_canon: &Path,
    rel: &str,
    require_existing_regular_file: bool,
) -> Result<PathBuf, ArtifactTransportError> {
    validate_safe_relative_artifact_path(rel).map_err(|e| {
        ArtifactTransportError::ContainmentViolation {
            path: rel.to_string(),
            reason: e.to_string(),
        }
    })?;

    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        return Err(ArtifactTransportError::ContainmentViolation {
            path: rel.to_string(),
            reason: "absolute path rejected".into(),
        });
    }

    let mut cur = root_canon.to_path_buf();
    let components: Vec<_> = rel_path.components().collect();
    for (idx, comp) in components.iter().enumerate() {
        let name = match comp {
            Component::Normal(s) => s,
            other => {
                return Err(ArtifactTransportError::ContainmentViolation {
                    path: rel.to_string(),
                    reason: format!("disallowed path component {other:?}"),
                });
            }
        };
        cur.push(name);
        let is_last = idx + 1 == components.len();
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(ArtifactTransportError::ContainmentViolation {
                        path: cur.display().to_string(),
                        reason: "symlink or reparse point rejected along artifact path".into(),
                    });
                }
                if is_last && require_existing_regular_file {
                    if !meta.file_type().is_file() {
                        return Err(ArtifactTransportError::InvalidArtifactFile {
                            artifact_id: rel.to_string(),
                            reason: "target exists but is not a regular file".into(),
                        });
                    }
                } else if !is_last && !meta.file_type().is_dir() {
                    return Err(ArtifactTransportError::ContainmentViolation {
                        path: cur.display().to_string(),
                        reason: "intermediate component is not a directory".into(),
                    });
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if is_last && require_existing_regular_file {
                    return Err(ArtifactTransportError::InvalidArtifactFile {
                        artifact_id: rel.to_string(),
                        reason: "artifact file does not exist".into(),
                    });
                }
                // Non-existent remaining suffix; ensure remaining components are pure Normal names.
                for rem in &components[idx + 1..] {
                    if !matches!(rem, Component::Normal(_)) {
                        return Err(ArtifactTransportError::ContainmentViolation {
                            path: rel.to_string(),
                            reason: format!("disallowed path component {rem:?}"),
                        });
                    }
                    cur.push(rem.as_os_str());
                }
                break;
            }
            Err(e) => {
                return Err(ArtifactTransportError::Io {
                    path: cur.display().to_string(),
                    reason: e.to_string(),
                });
            }
        }
    }

    if let Some(parent) = cur.parent() {
        if parent.exists() {
            let parent_canon =
                fs::canonicalize(parent).map_err(|e| ArtifactTransportError::Io {
                    path: parent.display().to_string(),
                    reason: e.to_string(),
                })?;
            if !parent_canon.starts_with(root_canon) {
                return Err(ArtifactTransportError::ContainmentViolation {
                    path: cur.display().to_string(),
                    reason: format!(
                        "parent '{}' escaped staging root '{}'",
                        parent_canon.display(),
                        root_canon.display()
                    ),
                });
            }
        }
    }

    if require_existing_regular_file {
        let final_canon = fs::canonicalize(&cur).map_err(|e| ArtifactTransportError::Io {
            path: cur.display().to_string(),
            reason: e.to_string(),
        })?;
        if !final_canon.starts_with(root_canon) {
            return Err(ArtifactTransportError::ContainmentViolation {
                path: cur.display().to_string(),
                reason: format!(
                    "resolved path '{}' escaped staging root '{}'",
                    final_canon.display(),
                    root_canon.display()
                ),
            });
        }
    }

    Ok(cur)
}

/// Atomically writes `bytes` to `target` using an exclusive same-directory temp file, flush, and
/// `sync_all`. Preserves integrity under crashes without overwriting arbitrary paths.
fn atomic_write_exclusive(target: &Path, bytes: &[u8]) -> Result<(), ArtifactTransportError> {
    let parent = target.parent().ok_or_else(|| ArtifactTransportError::Io {
        path: target.display().to_string(),
        reason: "target has no parent directory".into(),
    })?;
    fs::create_dir_all(parent).map_err(|e| ArtifactTransportError::Io {
        path: parent.display().to_string(),
        reason: e.to_string(),
    })?;

    let tmp_name = format!(
        ".staging.{}.{}.tmp",
        target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("artifact"),
        std::process::id()
    );
    let tmp_path = parent.join(tmp_name);
    let _ = fs::remove_file(&tmp_path);

    let write_res = (|| -> std::io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        f.write_all(bytes)?;
        f.flush()?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp_path, target)?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(ArtifactTransportError::Io {
            path: target.display().to_string(),
            reason: err.to_string(),
        });
    }
    Ok(())
}

/// Host-managed per-operation staging session for `cemp.worker.ipc` v1.1 artifact references.
///
/// Automatically cleans up the per-operation staging folder (`<staging_root>/<operation_id>`)
/// when dropped unless [`ArtifactTransportSession::disarm_cleanup`] or explicit [`Self::cleanup`]
/// has already removed it.
#[derive(Debug)]
pub struct ArtifactTransportSession {
    operation_id: String,
    session_root_canon: PathBuf,
    config: ArtifactStagingConfig,
    authorized_slots: Vec<AuthorizedOutputSlot>,
    keep_on_drop: bool,
    // A live lease prevents a concurrent reaper from deleting an active operation.
    _lease: File,
}

impl ArtifactTransportSession {
    /// Creates an isolated staging session under `workspace_staging_root/<operation_id>`.
    ///
    /// Rejects non-canonical symlink escapes if `workspace_staging_root` is itself a symlink.
    pub fn create(
        workspace_staging_root: &Path,
        operation_id: impl Into<String>,
        config: ArtifactStagingConfig,
    ) -> Result<Self, ArtifactTransportError> {
        let op_id = operation_id.into();
        validate_identifier("operation_id", &op_id).map_err(|e| {
            ArtifactTransportError::BindingViolation {
                artifact_id: op_id.clone(),
                reason: e.to_string(),
            }
        })?;

        if let Ok(meta) = fs::symlink_metadata(workspace_staging_root) {
            if meta.file_type().is_symlink() {
                return Err(ArtifactTransportError::ContainmentViolation {
                    path: workspace_staging_root.display().to_string(),
                    reason: "workspace staging root itself must not be a symlink".into(),
                });
            }
        }

        fs::create_dir_all(workspace_staging_root).map_err(|e| {
            ArtifactTransportError::InvalidStagingRoot {
                path: workspace_staging_root.display().to_string(),
                reason: e.to_string(),
            }
        })?;

        let base_canon = fs::canonicalize(workspace_staging_root).map_err(|e| {
            ArtifactTransportError::InvalidStagingRoot {
                path: workspace_staging_root.display().to_string(),
                reason: e.to_string(),
            }
        })?;

        if op_id.ends_with('.') || op_id.contains(':') {
            return Err(ArtifactTransportError::InvalidStagingRoot {
                path: op_id,
                reason: "operation ID must be a single portable directory name".into(),
            });
        }
        let op_dir = base_canon.join(&op_id);
        let staging_error = |e: std::io::Error| ArtifactTransportError::InvalidStagingRoot {
            path: op_dir.display().to_string(),
            reason: e.to_string(),
        };
        // Never adopt a directory left by another session, even if its ID matches.
        fs::create_dir(&op_dir).map_err(staging_error)?;
        let mut lease = File::create_new(op_dir.join(LEASE_NAME)).map_err(staging_error)?;
        lease.lock().map_err(staging_error)?;
        lease
            .write_all(lease_tag(&op_id).as_bytes())
            .map_err(staging_error)?;
        fs::create_dir(op_dir.join("in")).map_err(staging_error)?;
        fs::create_dir(op_dir.join("out")).map_err(staging_error)?;
        let session_root_canon =
            fs::canonicalize(&op_dir).map_err(|e| ArtifactTransportError::InvalidStagingRoot {
                path: op_dir.display().to_string(),
                reason: e.to_string(),
            })?;
        if session_root_canon.parent() != Some(base_canon.as_path()) {
            return Err(ArtifactTransportError::ContainmentViolation {
                path: session_root_canon.display().to_string(),
                reason: "session directory escaped workspace staging root".into(),
            });
        }

        Ok(Self {
            operation_id: op_id,
            session_root_canon,
            config,
            authorized_slots: Vec::new(),
            keep_on_drop: false,
            _lease: lease,
        })
    }

    pub fn operation_id(&self) -> &str {
        &self.operation_id
    }

    /// Canonical per-operation staging root (`artifact_root` passed to workers).
    pub fn artifact_root(&self) -> &Path {
        &self.session_root_canon
    }

    pub fn disarm_cleanup(&mut self) {
        self.keep_on_drop = true;
    }

    /// Stages `bytes` under `in/<file_name>` atomically and returns a signed/verified `ArtifactFileRef`.
    pub fn stage_input_bytes(
        &self,
        artifact_id: &str,
        file_name: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<ArtifactFileRef, ArtifactTransportError> {
        let len = bytes.len() as u64;
        if len > self.config.max_artifact_bytes {
            return Err(ArtifactTransportError::SizeLimitExceeded {
                artifact_id: artifact_id.to_string(),
                actual_bytes: len,
                limit_bytes: self.config.max_artifact_bytes,
            });
        }
        let rel = format!("in/{}", file_name);
        let target = resolve_contained_no_symlink(&self.session_root_canon, &rel, false)?;
        atomic_write_exclusive(&target, bytes)?;
        let sha256 = hex::encode(Sha256::digest(bytes));
        let reference = ArtifactFileRef {
            artifact_id: artifact_id.to_string(),
            media_type: media_type.to_string(),
            relative_path: rel,
            byte_length: len,
            sha256,
            direction: ArtifactTransportDirection::HostInputToWorker,
            request_operation_id: self.operation_id.clone(),
        };
        reference
            .validate(
                ArtifactTransportDirection::HostInputToWorker,
                &self.operation_id,
            )
            .map_err(|e| ArtifactTransportError::BindingViolation {
                artifact_id: artifact_id.to_string(),
                reason: e.to_string(),
            })?;
        Ok(reference)
    }

    /// Authorizes a confined output destination under `out/<file_name>` for worker responses.
    pub fn authorize_output_slot(
        &mut self,
        artifact_id: &str,
        file_name: &str,
        media_type: &str,
        max_byte_length: Option<u64>,
    ) -> Result<AuthorizedOutputSlot, ArtifactTransportError> {
        let rel = format!("out/{}", file_name);
        let limit = max_byte_length
            .unwrap_or(self.config.max_artifact_bytes)
            .min(self.config.max_artifact_bytes);
        let slot = AuthorizedOutputSlot {
            artifact_id: artifact_id.to_string(),
            media_type: media_type.to_string(),
            relative_path: rel.clone(),
            max_byte_length: limit,
        };
        slot.validate()
            .map_err(|e| ArtifactTransportError::BindingViolation {
                artifact_id: artifact_id.to_string(),
                reason: e.to_string(),
            })?;
        let _ = resolve_contained_no_symlink(&self.session_root_canon, &rel, false)?;
        self.authorized_slots.push(slot.clone());
        Ok(slot)
    }

    /// Reads and cryptographically verifies a worker-emitted output artifact against:
    /// - active `operation_id` and `WorkerOutputToHost` direction
    /// - host-authorized output slot (artifact_id + relative_path + byte limit)
    /// - workspace containment and non-symlink regular file verification
    /// - exact byte length and SHA-256 checksum
    pub fn read_verified_output_bytes(
        &self,
        artifact: &ArtifactFileRef,
    ) -> Result<Vec<u8>, ArtifactTransportError> {
        artifact
            .validate(
                ArtifactTransportDirection::WorkerOutputToHost,
                &self.operation_id,
            )
            .map_err(|e| ArtifactTransportError::BindingViolation {
                artifact_id: artifact.artifact_id.clone(),
                reason: e.to_string(),
            })?;

        let slot = self
            .authorized_slots
            .iter()
            .find(|s| {
                s.artifact_id == artifact.artifact_id && s.relative_path == artifact.relative_path
            })
            .ok_or_else(|| ArtifactTransportError::BindingViolation {
                artifact_id: artifact.artifact_id.clone(),
                reason: format!(
                    "output artifact '{}' at '{}' does not match any host-authorized output slot",
                    artifact.artifact_id, artifact.relative_path
                ),
            })?;

        let max_allowed = slot.max_byte_length.min(self.config.max_artifact_bytes);
        if artifact.byte_length > max_allowed {
            return Err(ArtifactTransportError::SizeLimitExceeded {
                artifact_id: artifact.artifact_id.clone(),
                actual_bytes: artifact.byte_length,
                limit_bytes: max_allowed,
            });
        }

        let resolved =
            resolve_contained_no_symlink(&self.session_root_canon, &artifact.relative_path, true)?;
        let meta = fs::symlink_metadata(&resolved).map_err(|e| ArtifactTransportError::Io {
            path: resolved.display().to_string(),
            reason: e.to_string(),
        })?;
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(ArtifactTransportError::InvalidArtifactFile {
                artifact_id: artifact.artifact_id.clone(),
                reason: "output target is not a regular non-symlink file".into(),
            });
        }
        let disk_len = meta.len();
        if disk_len > max_allowed {
            return Err(ArtifactTransportError::SizeLimitExceeded {
                artifact_id: artifact.artifact_id.clone(),
                actual_bytes: disk_len,
                limit_bytes: max_allowed,
            });
        }
        if disk_len != artifact.byte_length {
            return Err(ArtifactTransportError::IntegrityMismatch {
                artifact_id: artifact.artifact_id.clone(),
                field: "byte_length".into(),
                expected: artifact.byte_length.to_string(),
                actual: disk_len.to_string(),
            });
        }

        let mut file = File::open(&resolved).map_err(|e| ArtifactTransportError::Io {
            path: resolved.display().to_string(),
            reason: e.to_string(),
        })?;
        let mut out = Vec::with_capacity(disk_len as usize);
        let mut hasher = Sha256::new();
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let n = file
                .read(&mut chunk)
                .map_err(|e| ArtifactTransportError::Io {
                    path: resolved.display().to_string(),
                    reason: e.to_string(),
                })?;
            if n == 0 {
                break;
            }
            if (out.len() + n) as u64 > max_allowed {
                return Err(ArtifactTransportError::SizeLimitExceeded {
                    artifact_id: artifact.artifact_id.clone(),
                    actual_bytes: (out.len() + n) as u64,
                    limit_bytes: max_allowed,
                });
            }
            hasher.update(&chunk[..n]);
            out.extend_from_slice(&chunk[..n]);
        }

        if out.len() as u64 != artifact.byte_length {
            return Err(ArtifactTransportError::IntegrityMismatch {
                artifact_id: artifact.artifact_id.clone(),
                field: "byte_length".into(),
                expected: artifact.byte_length.to_string(),
                actual: out.len().to_string(),
            });
        }
        let actual_sha = hex::encode(hasher.finalize());
        if actual_sha != artifact.sha256 {
            return Err(ArtifactTransportError::IntegrityMismatch {
                artifact_id: artifact.artifact_id.clone(),
                field: "sha256".into(),
                expected: artifact.sha256.clone(),
                actual: actual_sha,
            });
        }

        Ok(out)
    }

    /// Explicitly deletes the per-operation staging directory.
    pub fn cleanup(mut self) -> Result<(), ArtifactTransportError> {
        self.keep_on_drop = true;
        if self.session_root_canon.exists() {
            fs::remove_dir_all(&self.session_root_canon).map_err(|e| {
                ArtifactTransportError::Io {
                    path: self.session_root_canon.display().to_string(),
                    reason: e.to_string(),
                }
            })?;
        }
        Ok(())
    }
}

impl Drop for ArtifactTransportSession {
    fn drop(&mut self) {
        if !self.keep_on_drop && self.session_root_canon.exists() {
            let _ = fs::remove_dir_all(&self.session_root_canon);
        }
    }
}

const LEASE_NAME: &str = ".cemp-operation";
fn lease_tag(id: &str) -> String {
    format!("cemp.worker.ipc/v1/{id}")
}

/// Removes only marked, unlocked operation directories. Unknown directories are preserved.
pub fn cleanup_stale_staging_dirs(staging_root: &Path, max_age: Duration) -> usize {
    if !fs::symlink_metadata(staging_root).is_ok_and(|m| m.is_dir()) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(staging_root) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let Ok(age) = now.duration_since(modified) else {
            continue;
        };
        if age < max_age {
            continue;
        }
        let marker = path.join(LEASE_NAME);
        if !fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let Ok(mut lease) = OpenOptions::new().read(true).write(true).open(marker) else {
            continue;
        };
        if lease.try_lock().is_err() {
            continue;
        }
        let expected = lease_tag(&entry.file_name().to_string_lossy());
        let mut tag = Vec::new();
        if Read::by_ref(&mut lease)
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut tag)
            .is_err()
            || tag != expected.as_bytes()
        {
            continue;
        }
        if fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}
