//! Provenance record for read-only Primavera P6 `.xer` imports.
//!
//! Explicitly distinct from M7.4 PDF document extraction (`ExtractionBatch`,
//! `HumanReviewRecord`) so XER imports never masquerade as LLM extraction or
//! human-approved engineering artifacts.

use crate::encoding::DetectedEncoding;
use crate::xer_model::XerDocument;
use cemp_schedule::TimestampUtc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Canonical schema version for [`XerImportProvenance`].
pub const XER_IMPORT_PROVENANCE_SCHEMA_VERSION: &str = "cemp.primavera.xer_import.v1";

/// Cryptographic and metadata provenance for a read-only Primavera P6 XER import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerImportProvenance {
    pub schema_version: String,
    /// Lowercase SHA-256 hex digest of the raw input `.xer` bytes.
    pub source_sha256: String,
    pub byte_len: usize,
    pub detected_encoding: DetectedEncoding,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub encoding_warnings: Vec<String>,
    pub xer_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_export_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_application: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_user_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_database_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_currency_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_p6_proj_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_project_short_name: Option<String>,
    /// Deterministic canonical SHA-256 of the mapped `cemp_schedule::ScheduleModel`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_model_sha256: Option<String>,
    /// Optional caller-supplied wall-clock import timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<TimestampUtc>,
    /// Ordered per-table row counts from the parsed XER document.
    pub table_row_counts: BTreeMap<String, usize>,
    /// Explicit governance statement clarifying read-only P6 import semantics.
    pub authority_boundary_note: String,
}

impl XerImportProvenance {
    /// Builds a [`XerImportProvenance`] record from a parsed [`XerDocument`].
    pub fn from_document(
        doc: &XerDocument,
        selected_p6_proj_id: Option<String>,
        selected_project_short_name: Option<String>,
        canonical_model_sha256: Option<String>,
        imported_at: Option<TimestampUtc>,
    ) -> Self {
        Self {
            schema_version: XER_IMPORT_PROVENANCE_SCHEMA_VERSION.to_string(),
            source_sha256: doc.source_sha256.clone(),
            byte_len: doc.byte_len,
            detected_encoding: doc.detected_encoding,
            encoding_warnings: doc.encoding_warnings.clone(),
            xer_version: doc.header.version.clone(),
            header_export_date: doc.header.export_date.clone(),
            header_application: doc.header.application.clone(),
            header_user_name: doc.header.user_name.clone(),
            header_database_name: doc.header.database_name.clone(),
            header_currency_code: doc.header.currency_code.clone(),
            selected_p6_proj_id,
            selected_project_short_name,
            canonical_model_sha256,
            imported_at,
            table_row_counts: doc.table_row_counts(),
            authority_boundary_note: "Read-only Primavera P6 XER import; exported P6 early/late/float dates are preserved strictly in adapter_extensions['primavera_p6'] and external_reference_notes rather than ScheduleCalculationResult."
                .to_string(),
        }
    }
}
