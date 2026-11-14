//! Non-destructive atomic filesystem output helper for exported Primavera files.
//!
//! Guards against:
//! - Overwriting original user templates or source files.
//! - Implicit overwrites unless explicitly authorized.
//! - Partial/corrupted writes (writes sibling temporary file and atomically renames).

use crate::encoding::compute_xer_bytes_sha256;
use crate::export_profile::PrimaveraExportResult;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

/// Errors raised during non-destructive artifact writing.
#[derive(Error, Debug)]
pub enum ExportFileWriteError {
    #[error("Invalid destination path '{path}': {reason}")]
    InvalidDestination { path: String, reason: String },
    #[error("Refusing to overwrite existing destination file '{0}' without overwrite_authorized")]
    DestinationAlreadyExists(String),
    #[error("Refusing to overwrite protected source/template path '{0}'")]
    ProtectedSourcePath(String),
    #[error("Filesystem I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Written artifact SHA-256 mismatch (expected {expected}, actual {actual})")]
    PostWriteDigestMismatch { expected: String, actual: String },
}

/// Outcome returned by [`write_export_artifact_atomic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenExportArtifact {
    pub destination: PathBuf,
    pub bytes_written: usize,
    pub verified_sha256: String,
}

/// Safely writes [`PrimaveraExportResult`] to `destination` without touching original inputs.
pub fn write_export_artifact_atomic(
    result: &PrimaveraExportResult,
    destination: &Path,
    overwrite_authorized: bool,
    protected_source_paths: &[&Path],
) -> Result<WrittenExportArtifact, ExportFileWriteError> {
    if destination.as_os_str().is_empty() {
        return Err(ExportFileWriteError::InvalidDestination {
            path: String::new(),
            reason: "Path cannot be empty".to_string(),
        });
    }
    if destination
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(ExportFileWriteError::InvalidDestination {
            path: destination.display().to_string(),
            reason: "Parent directory traversal ('..') is disallowed".to_string(),
        });
    }
    let Some(parent) = destination.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Err(ExportFileWriteError::InvalidDestination {
            path: destination.display().to_string(),
            reason: "Destination must include an explicit parent directory".to_string(),
        });
    };
    let Some(file_name) = destination.file_name().and_then(|s| s.to_str()) else {
        return Err(ExportFileWriteError::InvalidDestination {
            path: destination.display().to_string(),
            reason: "Destination must name a regular output file".to_string(),
        });
    };

    for protected in protected_source_paths {
        if paths_match(destination, protected) {
            return Err(ExportFileWriteError::ProtectedSourcePath(
                destination.display().to_string(),
            ));
        }
    }

    if destination.exists() && !overwrite_authorized {
        return Err(ExportFileWriteError::DestinationAlreadyExists(
            destination.display().to_string(),
        ));
    }

    fs::create_dir_all(parent)?;
    let tmp_path = parent.join(format!(
        ".{file_name}.cemp_tmp_{}",
        &result.manifest.output_sha256[..12.min(result.manifest.output_sha256.len())]
    ));
    let _ = fs::remove_file(&tmp_path);

    {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        f.write_all(&result.bytes)?;
        f.sync_all()?;
    }

    if destination.exists() && overwrite_authorized {
        fs::remove_file(destination)?;
    }
    fs::rename(&tmp_path, destination)?;

    let written_bytes = fs::read(destination)?;
    let actual_sha = compute_xer_bytes_sha256(&written_bytes);
    if actual_sha != result.manifest.output_sha256 {
        return Err(ExportFileWriteError::PostWriteDigestMismatch {
            expected: result.manifest.output_sha256.clone(),
            actual: actual_sha,
        });
    }

    Ok(WrittenExportArtifact {
        destination: destination.to_path_buf(),
        bytes_written: written_bytes.len(),
        verified_sha256: actual_sha,
    })
}

fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}
