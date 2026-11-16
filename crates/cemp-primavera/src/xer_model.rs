//! Typed read model for Primavera P6 XER documents and structured audit diagnostics.
//!
//! This module models raw parsed P6 XER structures deterministically without
//! conflating them with vendor-neutral [`cemp_schedule::ScheduleModel`] types.

use crate::encoding::{DetectedEncoding, XerEncoding, XerSecurityLimits};
use cemp_schedule::TimestampUtc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Schema version for parsed XER read models.
pub const XER_DOCUMENT_SCHEMA_VERSION: &str = "cemp.primavera.xer_document.v1";

/// Parsing strictness mode for `.xer` files.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum XerParseMode {
    /// Reject structural or malformed XER syntax errors immediately.
    #[default]
    Strict,
    /// Collect recoverable syntax diagnostics and continue scanning when safely possible,
    /// without guessing or shifting corrupted fields.
    Diagnostic,
}

/// Configuration controlling XER decoding, parsing, project selection, and audit behavior.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerReadOptions {
    /// Source character encoding policy. Defaults to [`XerEncoding::Auto`].
    #[serde(default)]
    pub encoding: XerEncoding,
    /// Parser error handling mode. Defaults to [`XerParseMode::Strict`].
    #[serde(default)]
    pub parse_mode: XerParseMode,
    /// Resource and size bounds protecting against malformed or oversized inputs.
    #[serde(default)]
    pub limits: XerSecurityLimits,
    /// Explicit P6 `proj_id` to import when an XER contains multiple `PROJECT` rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_project_id: Option<String>,
    /// When `true`, also runs CEMP's deterministic M7.2 CPM engine in a separate output
    /// (`recalculated_cpm`) without mixing it with exported P6 dates/floats.
    #[serde(default)]
    pub compute_cpm_after_import: bool,
    /// Optional explicit import timestamp; omitted defaults to epoch/deterministic metadata
    /// unless caller supplies wall-clock metadata outside the canonical report hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<TimestampUtc>,
}

impl Default for XerReadOptions {
    fn default() -> Self {
        Self {
            encoding: XerEncoding::Auto,
            parse_mode: XerParseMode::Strict,
            limits: XerSecurityLimits::default(),
            selected_project_id: None,
            compute_cpm_after_import: false,
            imported_at: None,
        }
    }
}

/// Severity level for XER parsing, mapping, and audit diagnostics.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum XerAuditSeverity {
    Info,
    Warning,
    Error,
    Fatal,
}

/// Logical category of an XER audit or parse diagnostic.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum XerAuditCategory {
    Encoding,
    Syntax,
    SecurityLimit,
    ProjectSelection,
    StructuralIntegrity,
    Calendar,
    Activity,
    Dependency,
    Resource,
    Cost,
    Constraint,
    DomainValidation,
    Provenance,
}

/// Structured machine-readable diagnostic emitted by the XER parser, mapper, or audit engine.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerAuditIssue {
    pub severity: XerAuditSeverity,
    pub category: XerAuditCategory,
    /// Stable diagnostic code (for example `"XER_ORPHAN_WBS_REF"`).
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    /// 1-based data row index within `table` when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_index: Option<usize>,
    /// 1-based line number in the decoded text stream when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

/// Parsed `ERMHDR` first-record metadata from a Primavera P6 XER file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerHeader {
    pub raw_line: String,
    pub source_line: usize,
    pub raw_fields: Vec<String>,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency_code: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_fields: Vec<String>,
}

/// Typed representation of a single `%R` record within an XER table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerRow {
    /// 1-based line number in the decoded XER stream.
    pub source_line: usize,
    /// 1-based row number within its owning [`XerTable`].
    pub row_index: usize,
    /// Exact raw tab-delimited values in column order (`\t` split preserves empty strings).
    pub values: Vec<String>,
    /// Named values keyed by `%F` header column name (order-independent lookup).
    pub fields_by_name: BTreeMap<String, String>,
    /// Number of fields present on this `%R` line.
    pub raw_column_count: usize,
    /// `true` if `raw_column_count != table.columns.len()` in Diagnostic mode.
    pub field_count_mismatch: bool,
}

impl XerRow {
    /// Returns the raw field value for `column`, if present in the table schema.
    pub fn get(&self, column: &str) -> Option<&str> {
        self.fields_by_name.get(column).map(String::as_str)
    }

    /// Returns the trimmed non-empty field value for `column`, or `None` if empty/missing.
    pub fn get_non_empty(&self, column: &str) -> Option<&str> {
        self.get(column)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }
}

/// Typed representation of a Primavera P6 XER `%T` / `%F` / `%R` table block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerTable {
    pub name: String,
    /// 1-based line number of the `%T` declaration.
    pub table_line: usize,
    /// 1-based line number of the `%F` header declaration.
    pub fields_line: usize,
    /// Declared `%F` column names in exact order.
    pub columns: Vec<String>,
    /// Duplicate `%F` column names observed, if any (reported in Diagnostic mode).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duplicate_columns: Vec<String>,
    /// Preserved rows in file order.
    pub rows: Vec<XerRow>,
}

/// Complete typed, lossless read model of a parsed Primavera P6 `.xer` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerDocument {
    pub schema_version: String,
    pub source_sha256: String,
    pub byte_len: usize,
    pub detected_encoding: DetectedEncoding,
    /// Non-fatal heuristic encoding or ambiguity warnings generated while decoding XER bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub encoding_warnings: Vec<String>,
    pub header: XerHeader,
    /// Tables indexed deterministically by table name (including unknown/custom tables).
    pub tables: BTreeMap<String, XerTable>,
    /// Exact original `%T` encounter order from the file.
    pub table_order: Vec<String>,
    pub total_rows: usize,
    /// 1-based line number of `%E`, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_marker_line: Option<usize>,
    /// Non-fatal parse diagnostics collected during `Diagnostic` mode.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parse_diagnostics: Vec<XerAuditIssue>,
}

impl XerDocument {
    /// Returns the table named `name`, if present.
    pub fn table(&self, name: &str) -> Option<&XerTable> {
        self.tables.get(name)
    }

    /// Returns a map of table name to row count in deterministic `BTreeMap` order.
    pub fn table_row_counts(&self) -> BTreeMap<String, usize> {
        self.tables
            .iter()
            .map(|(name, table)| (name.clone(), table.rows.len()))
            .collect()
    }
}
