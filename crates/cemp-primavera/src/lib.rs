//! # CEMP Primavera (`cemp-primavera`)
//!
//! Read-only, deterministic Primavera P6 `.xer` adapter and Schedule Audit crate for CEMP.
//!
//! ## Architecture Boundaries (M7.5)
//!
//! - Depends strictly on `cemp-schedule` (never the reverse), keeping `cemp-schedule`
//!   100% vendor-neutral.
//! - Read-only XER parsing, typed read model, canonical mapping, relational integrity
//!   auditing, and import provenance only.
//! - Does **not** write `.xer` or PMXML files (reserved for M7.6+), expose MCP tools,
//!   invoke live Primavera P6 COM/API services, or execute Python workers.

pub mod encoding;
pub mod xer_audit;
pub mod xer_calendar;
pub mod xer_mapping;
pub mod xer_model;
pub mod xer_parser;
pub mod xer_provenance;

pub use encoding::{
    compute_xer_bytes_sha256, decode_xer_bytes, DetectedEncoding, XerEncoding, XerEncodingError,
    XerSecurityLimits,
};
pub use xer_audit::{
    audit_xer_document, convert_domain_validation_issues, XerAuditCounts, XerAuditOverallStatus,
    XerAuditSummary, XerScheduleAuditReport, XER_AUDIT_REPORT_SCHEMA_VERSION,
};
pub use xer_calendar::{parse_p6_calendar_row, ParsedXerCalendar};
pub use xer_mapping::{
    inspect_and_audit_xer_bytes, map_xer_to_schedule_model, read_and_map_xer_bytes,
    XerMappingError, XerReadError, XerReadResult, XerScheduleMapping,
};
pub use xer_model::{
    XerAuditCategory, XerAuditIssue, XerAuditSeverity, XerDocument, XerHeader, XerParseMode,
    XerReadOptions, XerRow, XerTable, XER_DOCUMENT_SCHEMA_VERSION,
};
pub use xer_parser::{parse_xer_bytes, XerParseError};
pub use xer_provenance::{XerImportProvenance, XER_IMPORT_PROVENANCE_SCHEMA_VERSION};
