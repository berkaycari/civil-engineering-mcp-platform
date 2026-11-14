//! Source document descriptors, SHA-256 verification, security bounds, and
//! field-level evidence provenance for PDF-to-schedule extraction.
//!
//! Index conventions (strictly enforced):
//! - `pdf_page`: **1-based** page index (`>= 1`, `<= page_count` when known).
//! - `row_index`: **1-based** table row index (`>= 1` when present).
//! - `table_id`: stable non-empty trimmed identifier within an extraction batch.
//! - Document identity is the cryptographic `document_sha256` of the original
//!   bytes, never file name or file path.

use crate::cost::ExactDecimal;
use crate::ids::SourceDocumentId;
use crate::time::TimestampUtc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Configurable security and resource bounds applied to untrusted extraction payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractionLimits {
    pub max_source_documents: usize,
    pub max_evidence_per_field: usize,
    pub max_alternatives_per_field: usize,
    pub max_text_excerpt_chars: usize,
    pub max_label_chars: usize,
    pub max_notes_chars: usize,
    pub max_pdf_page: u32,
    pub max_table_rows: u32,
    pub max_wbs_nodes: usize,
    pub max_activities: usize,
    pub max_dependencies: usize,
    pub max_calendars: usize,
    pub max_resources: usize,
    pub max_resource_assignments: usize,
    pub max_cost_accounts: usize,
    pub max_constraints: usize,
    pub max_field_decisions: usize,
    pub max_json_depth: usize,
}

impl Default for ExtractionLimits {
    fn default() -> Self {
        Self {
            max_source_documents: 64,
            max_evidence_per_field: 32,
            max_alternatives_per_field: 16,
            max_text_excerpt_chars: 1_024,
            max_label_chars: 256,
            max_notes_chars: 2_048,
            max_pdf_page: 50_000,
            max_table_rows: 100_000,
            max_wbs_nodes: 10_000,
            max_activities: 50_000,
            max_dependencies: 200_000,
            max_calendars: 1_000,
            max_resources: 10_000,
            max_resource_assignments: 200_000,
            max_cost_accounts: 10_000,
            max_constraints: 50_000,
            max_field_decisions: 100_000,
            max_json_depth: 32,
        }
    }
}

/// Errors arising from document descriptors, SHA-256 verification, or evidence provenance.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ExtractionProvenanceError {
    #[error("Invalid SHA-256 digest '{value}': expected 64 lowercase hexadecimal characters")]
    InvalidSha256 { value: String },
    #[error("Document byte SHA-256 mismatch for '{source_document_id}': declared '{declared}', actual '{actual}'")]
    DocumentBytesHashMismatch {
        source_document_id: SourceDocumentId,
        declared: String,
        actual: String,
    },
    #[error("Invalid document_name '{name}': {reason}")]
    InvalidDocumentName { name: String, reason: String },
    #[error("Invalid media_type '{media_type}': expected non-empty trimmed MIME type")]
    InvalidMediaType { media_type: String },
    #[error("Invalid page_count '{page_count}': must be >= 1 when specified")]
    InvalidPageCount { page_count: u32 },
    #[error("Invalid pdf_page {pdf_page}: {reason}")]
    InvalidPdfPage { pdf_page: u32, reason: String },
    #[error("Invalid table row_index {row_index}: expected 1-based positive index")]
    InvalidRowIndex { row_index: u32 },
    #[error("Missing required table/page provenance for evidence kind {kind:?}: {reason}")]
    MissingRequiredLocation { kind: EvidenceKind, reason: String },
    #[error("Untrusted text limit exceeded in '{field}': {len} > {max} chars")]
    TextTooLong {
        field: String,
        len: usize,
        max: usize,
    },
    #[error("Control character detected in untrusted text field '{field}'")]
    ControlCharacterNotAllowed { field: String },
    #[error(
        "Source document '{source_document_id}' referenced by evidence does not exist in batch"
    )]
    UnknownSourceDocument {
        source_document_id: SourceDocumentId,
    },
    #[error(
        "Evidence SHA-256 mismatch for document '{source_document_id}': descriptor has '{descriptor_sha256}', evidence has '{evidence_sha256}'"
    )]
    EvidenceDocumentHashMismatch {
        source_document_id: SourceDocumentId,
        descriptor_sha256: String,
        evidence_sha256: String,
    },
}

/// Classification of the evidentiary origin for an extracted value.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    DocumentText,
    TableCell,
    TableRow,
    DiagramReference,
    UserProvided,
    ExternalReference,
}

impl EvidenceKind {
    /// Returns `true` when this evidence kind originates directly from a paginated document.
    pub const fn requires_pdf_page(self) -> bool {
        matches!(
            self,
            Self::DocumentText | Self::TableCell | Self::TableRow | Self::DiagramReference
        )
    }

    /// Returns `true` when tabular identifiers (`table_id`, 1-based `row_index`) apply strictly.
    pub const fn requires_table_location(self) -> bool {
        matches!(self, Self::TableCell | Self::TableRow)
    }
}

/// Exact page bounding box coordinates stored in deterministic [`ExactDecimal`] (no floats).
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct BoundingRegion {
    pub x: ExactDecimal,
    pub y: ExactDecimal,
    pub width: ExactDecimal,
    pub height: ExactDecimal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinate_space: Option<String>,
}

/// Vendor-neutral source document identity bound to cryptographic SHA-256 of the document bytes.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct SourceDocumentDescriptor {
    pub source_document_id: SourceDocumentId,
    /// Display file name (never a filesystem path and never treated as identity).
    pub document_name: String,
    pub media_type: String,
    /// Cryptographic SHA-256 digest of the original document bytes (64 lowercase hex chars).
    pub document_sha256: String,
    /// True only when CEMP independently hashed raw supplied bytes via [`verify_source_document_bytes`].
    /// Declared metadata hashes alone leave this `false`.
    #[serde(default)]
    pub bytes_independently_verified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<TimestampUtc>,
}

/// Field-level evidentiary citation tracing an extracted value back to source evidence.
///
/// Indexing rules:
/// - `pdf_page`: 1-based page number (`>= 1`).
/// - `row_index`: 1-based table row number (`>= 1`).
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct EvidenceReference {
    pub source_document_id: SourceDocumentId,
    pub source_document_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounding_region: Option<BoundingRegion>,
    pub evidence_kind: EvidenceKind,
}

/// Computes lowercase SHA-256 hex digest of raw document bytes in memory.
pub fn compute_bytes_sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Verifies `sha256` is strictly 64 lowercase hexadecimal ASCII characters.
pub fn validate_sha256_hex(sha256: &str) -> Result<(), ExtractionProvenanceError> {
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(ExtractionProvenanceError::InvalidSha256 {
            value: sha256.to_string(),
        });
    }
    Ok(())
}

/// Verifies raw supplied document bytes match `doc.document_sha256` without reading any file path.
pub fn verify_source_document_bytes(
    doc: &SourceDocumentDescriptor,
    bytes: &[u8],
) -> Result<(), ExtractionProvenanceError> {
    validate_sha256_hex(&doc.document_sha256)?;
    let actual = compute_bytes_sha256(bytes);
    if actual != doc.document_sha256 {
        return Err(ExtractionProvenanceError::DocumentBytesHashMismatch {
            source_document_id: doc.source_document_id.clone(),
            declared: doc.document_sha256.clone(),
            actual,
        });
    }
    Ok(())
}

/// Checks single-line untrusted metadata text (`field`, max chars, no control chars).
pub fn validate_untrusted_text(
    field: &str,
    text: &str,
    max_chars: usize,
    allow_newlines: bool,
) -> Result<(), ExtractionProvenanceError> {
    if text.chars().any(|c| {
        if allow_newlines && (c == '\n' || c == '\r' || c == '\t') {
            false
        } else {
            c.is_control()
        }
    }) {
        return Err(ExtractionProvenanceError::ControlCharacterNotAllowed {
            field: field.to_string(),
        });
    }
    let count = text.chars().count();
    if count > max_chars {
        return Err(ExtractionProvenanceError::TextTooLong {
            field: field.to_string(),
            len: count,
            max: max_chars,
        });
    }
    Ok(())
}

/// Validates a display `document_name` does not masquerade as a traversal path or empty string.
pub fn validate_document_display_name(
    name: &str,
    max_chars: usize,
) -> Result<(), ExtractionProvenanceError> {
    if name.trim().is_empty() || name != name.trim() {
        return Err(ExtractionProvenanceError::InvalidDocumentName {
            name: name.to_string(),
            reason: "document_name must be non-empty trimmed text".to_string(),
        });
    }
    if name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.chars().any(|c| c.is_control())
    {
        return Err(ExtractionProvenanceError::InvalidDocumentName {
            name: name.to_string(),
            reason: "document_name must be a file basename, never a directory/traversal path or control sequence".to_string(),
        });
    }
    validate_untrusted_text("document_name", name, max_chars, false)
}

/// Validates a [`SourceDocumentDescriptor`] strictly against structural and security bounds.
pub fn validate_source_document(
    doc: &SourceDocumentDescriptor,
    limits: &ExtractionLimits,
) -> Result<(), ExtractionProvenanceError> {
    doc.source_document_id.validate().map_err(|e| {
        ExtractionProvenanceError::InvalidDocumentName {
            name: doc.source_document_id.to_string(),
            reason: e.to_string(),
        }
    })?;
    validate_document_display_name(&doc.document_name, limits.max_label_chars)?;
    if doc.media_type.trim().is_empty() || doc.media_type != doc.media_type.trim() {
        return Err(ExtractionProvenanceError::InvalidMediaType {
            media_type: doc.media_type.clone(),
        });
    }
    validate_untrusted_text("media_type", &doc.media_type, limits.max_label_chars, false)?;
    validate_sha256_hex(&doc.document_sha256)?;
    if let Some(pages) = doc.page_count {
        if pages == 0 || pages > limits.max_pdf_page {
            return Err(ExtractionProvenanceError::InvalidPageCount { page_count: pages });
        }
    }
    if let Some(rev) = &doc.document_revision {
        validate_untrusted_text("document_revision", rev, limits.max_label_chars, false)?;
    }
    if let Some(sys) = &doc.source_system {
        validate_untrusted_text("source_system", sys, limits.max_label_chars, false)?;
    }
    Ok(())
}

/// Validates an [`EvidenceReference`] against known source documents and 1-based indexing conventions.
pub fn validate_evidence_reference(
    ev: &EvidenceReference,
    doc: Option<&SourceDocumentDescriptor>,
    limits: &ExtractionLimits,
) -> Result<(), ExtractionProvenanceError> {
    validate_sha256_hex(&ev.source_document_sha256)?;

    let Some(doc_desc) = doc else {
        return Err(ExtractionProvenanceError::UnknownSourceDocument {
            source_document_id: ev.source_document_id.clone(),
        });
    };

    if doc_desc.document_sha256 != ev.source_document_sha256 {
        return Err(ExtractionProvenanceError::EvidenceDocumentHashMismatch {
            source_document_id: ev.source_document_id.clone(),
            descriptor_sha256: doc_desc.document_sha256.clone(),
            evidence_sha256: ev.source_document_sha256.clone(),
        });
    }

    match ev.pdf_page {
        None if ev.evidence_kind.requires_pdf_page() => {
            return Err(ExtractionProvenanceError::MissingRequiredLocation {
                kind: ev.evidence_kind,
                reason: "Document evidence requires 1-based pdf_page".to_string(),
            });
        }
        Some(0) => {
            return Err(ExtractionProvenanceError::InvalidPdfPage {
                pdf_page: 0,
                reason: "pdf_page is 1-based and cannot be 0".to_string(),
            });
        }
        Some(p) if p > limits.max_pdf_page => {
            return Err(ExtractionProvenanceError::InvalidPdfPage {
                pdf_page: p,
                reason: format!("exceeds maximum supported page {}", limits.max_pdf_page),
            });
        }
        Some(p) => {
            if let Some(total) = doc_desc.page_count {
                if p > total {
                    return Err(ExtractionProvenanceError::InvalidPdfPage {
                        pdf_page: p,
                        reason: format!("exceeds declared document page_count {total}"),
                    });
                }
            }
        }
        None => {}
    }

    if let Some(r) = ev.row_index {
        if r == 0 || r > limits.max_table_rows {
            return Err(ExtractionProvenanceError::InvalidRowIndex { row_index: r });
        }
    }

    if ev.evidence_kind.requires_table_location() {
        let valid_table = ev
            .table_id
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty() && t == t.trim());
        if !valid_table || ev.row_index.is_none() {
            return Err(ExtractionProvenanceError::MissingRequiredLocation {
                kind: ev.evidence_kind,
                reason: "Table evidence requires non-empty trimmed table_id and 1-based row_index"
                    .to_string(),
            });
        }
    }

    if let Some(t) = &ev.table_id {
        if t.trim().is_empty() || t != t.trim() {
            return Err(ExtractionProvenanceError::MissingRequiredLocation {
                kind: ev.evidence_kind,
                reason: "table_id must be non-empty trimmed text".to_string(),
            });
        }
        validate_untrusted_text("table_id", t, limits.max_label_chars, false)?;
    }
    if let Some(c) = &ev.column_id {
        validate_untrusted_text("column_id", c, limits.max_label_chars, false)?;
    }
    if let Some(cl) = &ev.column_label {
        validate_untrusted_text("column_label", cl, limits.max_label_chars, false)?;
    }
    if let Some(excerpt) = &ev.text_excerpt {
        validate_untrusted_text("text_excerpt", excerpt, limits.max_text_excerpt_chars, true)?;
    }
    if let Some(bbox) = &ev.bounding_region {
        if let Some(space) = &bbox.coordinate_space {
            validate_untrusted_text("coordinate_space", space, limits.max_label_chars, false)?;
        }
    }

    Ok(())
}
