//! # CEMP Primavera (`cemp-primavera`)
//!
//! Deterministic Primavera P6 read (`M7.5`) and PMXML / XER export (`M7.6`) adapter crate for CEMP.
//!
//! ## Architecture Boundaries (`M7.5` + `M7.6`)
//!
//! - Depends strictly on `cemp-schedule` (never the reverse), keeping `cemp-schedule`
//!   100% vendor-neutral.
//! - Provides read-only `.xer` parsing, auditing, and provenance (`M7.5`) plus deterministic,
//!   version-aware XER and native Oracle Primavera P6 XML (PMXML) exporters (`M7.6`).
//! - Does **not** expose MCP tools (`M7.7`), invoke live Primavera P6 COM/API services (`M7.8`),
//!   or execute Python workers.

pub mod capability_matrix;
pub mod encoding;
pub mod eppm_adapter;
pub mod export_canonical;
pub mod export_fs;
pub mod export_profile;
pub mod field_mapping_matrix;
pub mod fixture_catalog;
pub mod host_roundtrip;
pub mod p6_extensions;
pub mod pmxml_export;
pub mod pmxml_parser;
pub mod pmxml_patch;
pub mod pmxml_xsd;
pub mod workflow_capability_matrix;
pub mod xer_audit;
pub mod xer_calendar;
pub mod xer_export;
pub mod xer_inventory;
pub mod xer_mapping;
pub mod xer_model;
pub mod xer_parser;
pub mod xer_patch;
pub mod xer_provenance;
pub mod xer_template;

pub use capability_matrix::{
    default_primavera_capability_matrix, PrimaveraCapabilityCell, PrimaveraCapabilityMatrix,
    PrimaveraCapabilityOperation, PrimaveraDatabaseMode, PrimaveraEvidenceLevel,
    PRIMAVERA_CAPABILITY_MATRIX_SCHEMA_VERSION,
};
pub use encoding::{
    compute_xer_bytes_sha256, decode_xer_bytes, decode_xer_bytes_with_warnings, encode_xer_text,
    DetectedEncoding, XerEncoding, XerEncodingError, XerSecurityLimits,
};
pub use eppm_adapter::{
    EppmActivityRecord, EppmAdapterConfig, EppmAdapterError, EppmAllowedWriteOperation,
    EppmCalendarRecord, EppmClient, EppmCredentials, EppmImmutableSnapshot, EppmJobJournal,
    EppmJobJournalState, EppmJobKind, EppmPage, EppmProjectSummary, EppmRelationshipRecord,
    EppmRemoteJobPollStatus, EppmRestTransport, EppmServerCapabilities, EppmWbsRecord,
    EppmWriteApplyResult, EppmWritePreviewPlan, EppmWriteReceipt, PrimaveraTargetDeployment,
    EPPM_JOB_JOURNAL_SCHEMA_VERSION, EPPM_WRITE_APPROVAL_DOMAIN,
};
pub use export_canonical::{
    build_canonical_export_package, CanonicalExportPackage, ExportActivity,
    ExportActivityCodeAssignment, ExportActivityCodeType, ExportActivityCodeValue,
    ExportAuthorizationContext, ExportBaselineActivity, ExportBaselineProject, ExportCalendar,
    ExportCalendarException, ExportConstraintInfo, ExportCostAccount, ExportCurrency,
    ExportDependency, ExportProject, ExportResource, ExportResourceAssignment, ExportUdfType,
    ExportUdfValue, ExportUnit, ExportWbs, P6IdRegistry, ReservedP6Ids,
};
pub use export_fs::{write_export_artifact_atomic, ExportFileWriteError, WrittenExportArtifact};
pub use export_profile::{
    ComparisonEquivalence, CompatibilityGatePolicy, ExportArtifactCertification,
    ExportAuthorizationPolicy, ExportDiagnosticSeverity, ExportExecutionMetadata,
    ExportIdMappingEntry, ExportIdMappingManifest, FeatureLossRecord, IdAllocationOrigin,
    P6ChecksumStatus, PrimaveraExportCapabilities, PrimaveraExportDiagnostic,
    PrimaveraExportEntityCounts, PrimaveraExportFormat, PrimaveraExportManifest,
    PrimaveraExportMode, PrimaveraExportResult, PrimaveraExportValidationReport,
    PrimaveraExportVersion, PRIMAVERA_EXPORT_MANIFEST_SCHEMA_VERSION,
    PRIMAVERA_EXPORT_VALIDATION_SCHEMA_VERSION,
};
pub use field_mapping_matrix::{
    primavera_field_mapping_matrix, FieldFidelityLevel, FieldMappingEntry, FieldMappingMatrix,
    FIELD_MAPPING_MATRIX_SCHEMA_VERSION,
};
pub use fixture_catalog::{
    build_sanitized_fixture_corpus, evaluate_host_fixture_gate, FixtureCatalogEntry, FixtureOrigin,
    FixtureVisibility, HostFixtureGateReport,
};
pub use host_roundtrip::{
    build_p6_h1_operator_handoff_cases, check_update_existing_isolation,
    compare_schedule_roundtrip, EntityIdentityRemap, FieldDelta, FieldDeltaKind,
    HostRoundTripComparisonReport, HostRoundTripEvidenceRecord, HostRoundTripEvidenceStatus,
    HostRoundTripPhase, P6HostEnvironment, P6ImportAction, P6ImportObjectAction,
    P6ImportSettingsAllowlist, HOST_ROUNDTRIP_EVIDENCE_SCHEMA_VERSION,
};
pub use p6_extensions::{
    PrimaveraActivityCodeAssignment, PrimaveraActivityCodeScope, PrimaveraActivityCodeType,
    PrimaveraActivityCodeValue, PrimaveraBaselineActivitySnapshot, PrimaveraBaselineSummary,
    PrimaveraUdfDataType, PrimaveraUdfDefinition, PrimaveraUdfTargetTable, PrimaveraUdfValue,
    EXT_ACTIVITY_CODES, EXT_ACTIVITY_CODE_TYPES, EXT_ACTIVITY_CODE_VALUES, EXT_BASELINE,
    EXT_P6_ACCT_ID, EXT_UDFS, EXT_UDF_DEFINITIONS, PRIMAVERA_EXT_KEY,
};
pub use pmxml_export::{
    export_schedule_model_to_pmxml, PmxmlExportError, PmxmlExportOptions, PmxmlSchemaSource,
    PmxmlXsdValidationEvidence,
};
pub use pmxml_parser::{
    compare_xer_and_pmxml_shared_fields, inspect_pmxml_inventory, read_and_map_pmxml_bytes,
    PmxmlAuditReport, PmxmlImportProvenance, PmxmlInventoryReport, PmxmlMappingError,
    PmxmlParseError, PmxmlProjectInventoryItem, PmxmlReadError, PmxmlReadOptions, PmxmlReadResult,
    PmxmlSecurityLimits, SharedFieldParityDifference, SharedFieldParityReport,
    PMXML_IMPORT_PROVENANCE_SCHEMA_VERSION, PMXML_INVENTORY_SCHEMA_VERSION,
};
pub use pmxml_patch::{
    apply_pmxml_patch_transactional, preview_pmxml_patch, PmxmlPatchApplyResult, PmxmlPatchError,
    PmxmlPatchFieldChange, PmxmlPatchOperation, PmxmlPatchPlan, PmxmlPatchPreviewReport,
    PMXML_PATCH_APPROVAL_DOMAIN,
};
pub use pmxml_xsd::validate_pmxml_against_local_xsd;
pub use workflow_capability_matrix::{
    build_complete_workflow_capability_matrix, query_workflow_capability, CapabilityActionKind,
    CapabilityAvailability, CompleteWorkflowCapabilityMatrix, WorkflowCapabilityEntry,
    WorkflowCapabilityFamily, WORKFLOW_CAPABILITY_MATRIX_SCHEMA_VERSION,
};
pub use xer_audit::{
    audit_xer_document, convert_domain_validation_issues, XerAuditCounts, XerAuditOverallStatus,
    XerAuditSummary, XerScheduleAuditReport, XER_AUDIT_REPORT_SCHEMA_VERSION,
};
pub use xer_calendar::{parse_p6_calendar_row, ParsedXerCalendar};
pub use xer_export::{
    compare_xer_round_trip, export_schedule_model_to_xer, XerExportError, XerExportOptions,
};
pub use xer_inventory::{
    build_xer_inventory_from_doc, inspect_xer_inventory, XerBaselineLink, XerCalendarInventoryItem,
    XerInventoryReport, XerProjectInventoryItem, XerUnsupportedTableCount,
    XER_INVENTORY_SCHEMA_VERSION,
};
pub use xer_mapping::{
    inspect_and_audit_xer_bytes, map_xer_to_schedule_model, read_and_map_xer_bytes,
    XerMappingError, XerReadError, XerReadResult, XerScheduleMapping,
};
pub use xer_model::{
    XerAuditCategory, XerAuditIssue, XerAuditSeverity, XerDocument, XerHeader, XerParseMode,
    XerReadOptions, XerRow, XerTable, XER_DOCUMENT_SCHEMA_VERSION,
};
pub use xer_parser::{parse_xer_bytes, XerParseError};
pub use xer_patch::{
    apply_xer_patch_transactional, preview_xer_patch, reconcile_publication_journal,
    PublicationJournal, PublicationJournalEntry, PublicationJournalState, PublicationRecoveryKind,
    XerPatchApplyResult, XerPatchError, XerPatchErrorDetails, XerPatchFieldChange,
    XerPatchOperation, XerPatchPlan, XerPatchPreviewReport, XER_PATCH_APPROVAL_DOMAIN,
    XER_PUBLICATION_JOURNAL_SCHEMA_VERSION, XER_PUBLISH_JOURNAL_REL_PATH,
    XER_PUBLISH_LOCK_REL_PATH,
};
pub use xer_provenance::{XerImportProvenance, XER_IMPORT_PROVENANCE_SCHEMA_VERSION};
pub use xer_template::{
    build_synthetic_test_xer_template, load_and_verify_xer_template, ParsedXerTemplate,
    XerTemplateError, XerTemplateOrigin, XerTemplateSpec,
};
