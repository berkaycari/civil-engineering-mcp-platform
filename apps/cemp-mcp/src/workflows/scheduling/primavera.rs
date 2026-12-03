//! MCP handlers for `cemp_schedule_primavera_export` and `cemp_schedule_xer_audit`.

use super::build_and_validate::{summarize_cpm_output, CpmSummaryView};
use super::{
    build_provenance_summary, enforce_model_collection_limits, enforce_request_bounds,
    read_bounded_workspace_bytes, resolve_safe_read_file, resolve_safe_write_file,
    resolve_schedule_model_input, SchedulingDiagnostic, SchedulingErrorKind, SchedulingMcpLimits,
    SchedulingOutcomeKind, SchedulingToolError, SchedulingToolResponse,
    SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION,
};
use cemp_primavera::{
    audit_xer_document, build_synthetic_test_xer_template, build_xer_inventory_from_doc,
    compute_xer_bytes_sha256, export_schedule_model_to_pmxml, export_schedule_model_to_xer,
    inspect_pmxml_inventory, map_xer_to_schedule_model, parse_xer_bytes, read_and_map_pmxml_bytes,
    write_export_artifact_atomic, CompatibilityGatePolicy, DetectedEncoding,
    ExportArtifactCertification, ExportAuthorizationPolicy, ExportDiagnosticSeverity,
    ExportExecutionMetadata, ExportFileWriteError, PmxmlAuditReport, PmxmlExportError,
    PmxmlExportOptions, PmxmlImportProvenance, PmxmlInventoryReport, PmxmlMappingError,
    PmxmlParseError, PmxmlReadError, PmxmlReadOptions, PmxmlSchemaSource, PmxmlSecurityLimits,
    PrimaveraExportDiagnostic, PrimaveraExportFormat, PrimaveraExportManifest, PrimaveraExportMode,
    PrimaveraExportResult, PrimaveraExportValidationReport, PrimaveraExportVersion, XerEncoding,
    XerExportError, XerExportOptions, XerImportProvenance, XerInventoryReport, XerMappingError,
    XerParseError, XerParseMode, XerReadOptions, XerScheduleAuditReport, XerSecurityLimits,
    XerTemplateOrigin, XerTemplateSpec,
};
use cemp_project::manifest::{ArtifactManifest, ArtifactType, ManifestError};
use cemp_project::security::write_file_atomically;
use cemp_schedule::{
    compute_bytes_sha256, enforce_json_nesting_depth, ExtractionBatch, ExtractionLimits,
    HumanReviewRecord, ScheduleModel, TimestampUtc,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const fn default_true() -> bool {
    true
}

const fn default_require_human_review() -> ExportAuthorizationPolicy {
    ExportAuthorizationPolicy::RequireHumanReview
}

/// Optional reference XER template source passed into `export_primavera_file`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportTemplateInput {
    /// Workspace-relative `.xer` template file path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_file: Option<String>,
    /// Use built-in synthetic test XER template (`SyntheticTestTemplate`); never ImportReady.
    #[serde(default)]
    pub use_synthetic_test_template: bool,
    /// Required SHA-256 hex digest when `template_file` is supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_sha256: Option<String>,
    /// Origin declaration (`genuine_verified_p6_template` or `synthetic_test_template`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<XerTemplateOrigin>,
    /// Optional human description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Input parameters for `export_primavera_file`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportPrimaveraFileParams {
    /// Inline canonical [`ScheduleModel`] JSON payload (mutually exclusive with `schedule_model_file`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_model: Option<ScheduleModel>,
    /// Workspace-relative path to a canonical [`ScheduleModel`] JSON file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_model_file: Option<String>,
    /// Inline M7.4 extraction batch (optional unless source-aware provenance is attached).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_batch: Option<ExtractionBatch>,
    /// Workspace-relative path to an M7.4 extraction batch JSON file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_batch_file: Option<String>,
    /// Inline M7.4 human review record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_review: Option<HumanReviewRecord>,
    /// Workspace-relative path to an M7.4 human review record JSON file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_review_file: Option<String>,
    /// Primavera export format (`xer` or `pmxml`). Note: `pmxml` is native Oracle P6 XML, NOT MS Project XML.
    pub format: PrimaveraExportFormat,
    /// Strict target P6 version (e.g. `P6R22_12`, `P6R21_12`, `P6R20_12`, `P6R19_12`, `P6R18_8`, `P6R17_12`, `P6R16_2`, `P6R15_2`).
    pub target_version: String,
    /// Workspace-relative destination output file path (relative only; no traversal/symlinks outside workspace).
    pub output_file: String,
    /// Must be `true` to replace an existing non-source destination file (default `false`).
    #[serde(default)]
    pub overwrite_authorized: bool,
    /// Export mode (`strict` or `preview`). Defaults to `strict`.
    #[serde(default)]
    pub mode: PrimaveraExportMode,
    /// Native compatibility gate policy. Defaults to `require_verified_native_compatibility`.
    #[serde(default)]
    pub compatibility_policy: CompatibilityGatePolicy,
    /// M7.4 approval policy. Defaults to `require_human_review` (fail closed without approving HumanReviewRecord).
    #[serde(default = "default_require_human_review")]
    pub authorization_policy: ExportAuthorizationPolicy,
    /// Preserve existing valid P6 internal IDs from `adapter_extensions["primavera_p6"]` (default `true`).
    #[serde(default = "default_true")]
    pub preserve_existing_p6_ids: bool,
    /// Optional XER character encoding (`utf8`, `windows1254`, `windows1252`, etc.; default `utf8`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<XerEncoding>,
    /// Optional XER reference template source (applicable when `format == "xer"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<ExportTemplateInput>,
    /// Optional PMXML XSD provenance (applicable when `format == "pmxml"`). Defaults to `none_available`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pmxml_schema_source: Option<PmxmlSchemaSource>,
    /// Optional deterministic timestamp recorded solely in runtime execution metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported_at: Option<TimestampUtc>,
    /// When `true`, fail closed unless `manifest.json` exists and artifact registration commits cleanly.
    #[serde(default)]
    pub require_manifest_registration: bool,
    /// Optional security/resource bounds override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SchedulingMcpLimits>,
}

/// Structured output returned by `export_primavera_file`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportPrimaveraFileData {
    pub output_file: String,
    pub bytes_written: usize,
    pub verified_sha256: String,
    pub certification: ExportArtifactCertification,
    #[serde(default)]
    pub preview_artifact_written: bool,
    pub format_note: String,
    #[serde(default)]
    pub manifest_registered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_artifact_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered_project_revision: Option<u64>,
    pub manifest: PrimaveraExportManifest,
    pub validation_report: PrimaveraExportValidationReport,
}

/// Input parameters for `read_and_audit_schedule`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadAndAuditScheduleParams {
    /// Workspace-relative path to a Primavera P6 `.xer` file (mutually exclusive with `xer_text`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xer_file: Option<String>,
    /// Optional bounded inline `.xer` content string (UTF-8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xer_text: Option<String>,
    /// Parsing strictness (`strict` or `diagnostic`, default `strict`).
    #[serde(default)]
    pub parse_mode: XerParseMode,
    /// Character encoding policy (`auto`, `utf8`, `utf8_bom`, `windows1252`, `windows1254`, `latin1`).
    #[serde(default)]
    pub encoding: XerEncoding,
    /// Explicit P6 `proj_id` when XER contains multiple `PROJECT` rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_project_id: Option<String>,
    /// Optionally compute CEMP M7.2 CPM strictly separately in `recalculated_cpm` (default `false`).
    #[serde(default)]
    pub compute_cpm_after_import: bool,
    /// Include canonical mapped `ScheduleModel` in response (default `true`).
    #[serde(default = "default_true")]
    pub include_mapped_model: bool,
    /// Include activity detail slice inside `recalculated_cpm` (default `true`).
    #[serde(default = "default_true")]
    pub include_cpm_activity_details: bool,
    /// Optional import timestamp metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<TimestampUtc>,
    /// When `true`, return a cheap project/encoding/calendar/baseline inventory without failing on multi-project ambiguity.
    #[serde(default)]
    pub inventory_only: bool,
    /// Optional security/resource bounds override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SchedulingMcpLimits>,
}

/// Structured output returned by `read_and_audit_schedule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadAndAuditScheduleData {
    pub selected_p6_proj_id: String,
    pub source_sha256: String,
    pub byte_len: usize,
    pub detected_encoding: DetectedEncoding,
    pub p6_reference_separation_note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory: Option<XerInventoryReport>,
    pub audit_report: XerScheduleAuditReport,
    pub import_provenance: XerImportProvenance,
    pub audit_issues_truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mapped_model: Option<ScheduleModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recalculated_cpm: Option<CpmSummaryView>,
}

/// Input parameters for `cemp_schedule_pmxml_audit`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadAndAuditPmxmlParams {
    /// Workspace-relative path to a Primavera P6 PMXML `.xml` file (mutually exclusive with `pmxml_text`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pmxml_file: Option<String>,
    /// Optional bounded inline PMXML content string (UTF-8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pmxml_text: Option<String>,
    /// Explicit PMXML `<Project>` `Id` or `ObjectId` when multiple `<Project>` elements exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_project_id: Option<String>,
    /// When `true`, return cheap PMXML project/namespace inventory without full mapping.
    #[serde(default)]
    pub inventory_only: bool,
    /// Optionally compute CEMP M7.2 CPM strictly separately in `recalculated_cpm` (default `false`).
    #[serde(default)]
    pub compute_cpm_after_import: bool,
    /// Include canonical mapped `ScheduleModel` in response (default `true`).
    #[serde(default = "default_true")]
    pub include_mapped_model: bool,
    /// Include activity detail slice inside `recalculated_cpm` (default `true`).
    #[serde(default = "default_true")]
    pub include_cpm_activity_details: bool,
    /// Optional workspace-relative local Oracle P6 `.xsd` file to execute local schema validation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xsd_file: Option<String>,
    /// Optional import timestamp metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<TimestampUtc>,
    /// Optional security/resource bounds override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SchedulingMcpLimits>,
}

/// Structured output returned by `cemp_schedule_pmxml_audit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadAndAuditPmxmlData {
    pub source_sha256: String,
    pub byte_len: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory: Option<PmxmlInventoryReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_report: Option<PmxmlAuditReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_provenance: Option<PmxmlImportProvenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mapped_model: Option<ScheduleModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recalculated_cpm: Option<CpmSummaryView>,
}

pub fn parse_mcp_primavera_version(
    raw: &str,
) -> Result<PrimaveraExportVersion, SchedulingToolError> {
    let trimmed = raw.trim();
    let ver = match trimmed {
        "P6R20_12" | "p6r20_12" | "p6_r20_12" => PrimaveraExportVersion::P6R20_12,
        "P6R21_12" | "p6r21_12" | "p6_r21_12" => PrimaveraExportVersion::P6R21_12,
        "P6R22_12" | "p6r22_12" | "p6_r22_12" => PrimaveraExportVersion::P6R22_12,
        "P6R23_12" | "p6r23_12" | "p6_r23_12" => PrimaveraExportVersion::P6R23_12,
        "P6R24_12" | "p6r24_12" | "p6_r24_12" => PrimaveraExportVersion::P6R24_12,
        "P6R25_12" | "p6r25_12" | "p6_r25_12" => PrimaveraExportVersion::P6R25_12,
        other => PrimaveraExportVersion::parse_strict(other),
    };
    if let PrimaveraExportVersion::Unsupported(ref u) = ver {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::UnsupportedOperation,
            "UNSUPPORTED_PRIMAVERA_VERSION",
            format!(
                "Unsupported Primavera P6 target_version '{u}'. Supported versions: 20.12 (P6R20_12), 21.12 (P6R21_12), 22.12 (P6R22_12), 23.12 (P6R23_12), 24.12 (P6R24_12), 25.12 (P6R25_12)."
            ),
        ));
    }
    Ok(ver)
}

pub fn handle_export_primavera_file(
    workspace: &Path,
    params: &ExportPrimaveraFileParams,
) -> Result<SchedulingToolResponse<ExportPrimaveraFileData>, SchedulingToolError> {
    let limits = params.limits.clone().unwrap_or_default();
    enforce_request_bounds(params, &limits)?;

    let target_version = parse_mcp_primavera_version(&params.target_version)?;

    let (model, model_file_opt) = resolve_schedule_model_input(
        workspace,
        params.schedule_model.as_ref(),
        params.schedule_model_file.as_deref(),
        "schedule_model",
        &limits,
    )?;

    let model_sha256 = model.canonical_sha256().map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "MODEL_HASH_FAILED",
            e.to_string(),
        )
    })?;

    let mut protected_canon_paths: Vec<PathBuf> = Vec::new();
    if let Some((_, ref canon)) = model_file_opt {
        protected_canon_paths.push(canon.clone());
    }

    let (batch_opt, batch_canon) = resolve_optional_json_input::<ExtractionBatch>(
        workspace,
        params.extraction_batch.as_ref(),
        params.extraction_batch_file.as_deref(),
        "extraction_batch",
        &limits,
    )?;
    if let Some(p) = batch_canon {
        protected_canon_paths.push(p);
    }

    let (review_opt, review_canon) = resolve_optional_json_input::<HumanReviewRecord>(
        workspace,
        params.human_review.as_ref(),
        params.human_review_file.as_deref(),
        "human_review",
        &limits,
    )?;
    if let Some(p) = review_canon {
        protected_canon_paths.push(p);
    }

    let template_spec = match (&params.format, &params.template) {
        (PrimaveraExportFormat::Pmxml, Some(_)) => {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::InvalidRequest,
                "TEMPLATE_NOT_APPLICABLE_TO_PMXML",
                "XER reference template cannot be supplied when format is 'pmxml'.",
            ));
        }
        (PrimaveraExportFormat::Xer, Some(tpl_in)) => {
            let (spec, tpl_canon) =
                resolve_xer_template_input(workspace, tpl_in, &target_version, &limits)?;
            if let Some(p) = tpl_canon {
                protected_canon_paths.push(p);
            }
            Some(spec)
        }
        (_, None) => None,
    };

    let manifest_path = workspace.join("manifest.json");
    if manifest_path.exists() {
        protected_canon_paths
            .push(std::fs::canonicalize(&manifest_path).unwrap_or_else(|_| manifest_path.clone()));
    } else if params.require_manifest_registration {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::InvalidRequest,
            "PROJECT_MANIFEST_REQUIRED",
            "Workspace 'manifest.json' does not exist while require_manifest_registration=true; initialize the CEMP project manifest first.",
        ));
    }

    if manifest_path.is_file() {
        let existing_manifest = ArtifactManifest::load_from_file(&manifest_path).map_err(|e| {
            SchedulingToolError::new(
                SchedulingErrorKind::ExportWriteFailure,
                "INVALID_PROJECT_MANIFEST",
                format!("Failed to load workspace 'manifest.json': {e}"),
            )
        })?;
        if let Some(ref model_pid) = model.revision.cemp_project_id {
            if model_pid != &existing_manifest.project_id {
                return Err(SchedulingToolError::new(
                    SchedulingErrorKind::StaleApproval,
                    "MANIFEST_PROJECT_MISMATCH",
                    format!(
                        "ScheduleModel revision.cemp_project_id '{}' does not match workspace manifest.json project_id '{}'.",
                        model_pid, existing_manifest.project_id
                    ),
                ));
            }
        }
        if let Some(model_rev) = model.revision.cemp_project_revision {
            if model_rev != existing_manifest.project_revision {
                return Err(SchedulingToolError::new(
                    SchedulingErrorKind::StaleApproval,
                    "MANIFEST_REVISION_MISMATCH",
                    format!(
                        "ScheduleModel revision.cemp_project_revision {} does not match workspace manifest.json project_revision {}.",
                        model_rev, existing_manifest.project_revision
                    ),
                ));
            }
        }
    }

    let protected_refs: Vec<&Path> = protected_canon_paths.iter().map(PathBuf::as_path).collect();

    // Validate output destination path & overwrite permission BEFORE generating/writing artifact.
    let (norm_out, canon_dest) = resolve_safe_write_file(
        workspace,
        &params.output_file,
        params.overwrite_authorized,
        &protected_refs,
    )?;

    let execution_metadata = ExportExecutionMetadata {
        exported_at: params.exported_at,
    };

    let export_result: PrimaveraExportResult = match params.format {
        PrimaveraExportFormat::Xer => {
            let opts = XerExportOptions {
                target_version,
                mode: params.mode,
                compatibility_policy: params.compatibility_policy,
                authorization_policy: params.authorization_policy,
                preserve_existing_p6_ids: params.preserve_existing_p6_ids,
                encoding: params.encoding.unwrap_or(XerEncoding::Utf8),
                template: template_spec,
                execution_metadata,
                extraction_limits: ExtractionLimits::default(),
                self_validation_limits: XerSecurityLimits {
                    max_file_bytes: limits.max_file_bytes,
                    ..XerSecurityLimits::default()
                },
                ..XerExportOptions::default()
            };
            export_schedule_model_to_xer(&model, &opts, batch_opt.as_ref(), review_opt.as_ref())
                .map_err(|err| {
                    map_xer_export_error(
                        err,
                        &model,
                        model_sha256.clone(),
                        model_file_opt.as_ref().map(|(r, _)| r.clone()),
                    )
                })?
        }
        PrimaveraExportFormat::Pmxml => {
            let opts = PmxmlExportOptions {
                target_version,
                mode: params.mode,
                compatibility_policy: params.compatibility_policy,
                authorization_policy: params.authorization_policy,
                preserve_existing_p6_ids: params.preserve_existing_p6_ids,
                schema_source: params
                    .pmxml_schema_source
                    .clone()
                    .unwrap_or(PmxmlSchemaSource::NoneAvailable),
                execution_metadata,
                extraction_limits: ExtractionLimits::default(),
                ..PmxmlExportOptions::default()
            };
            export_schedule_model_to_pmxml(&model, &opts, batch_opt.as_ref(), review_opt.as_ref())
                .map_err(|err| {
                map_pmxml_export_error(
                    err,
                    &model,
                    model_sha256.clone(),
                    model_file_opt.as_ref().map(|(r, _)| r.clone()),
                )
            })?
        }
    };

    let previous_dest_bytes: Option<Vec<u8>> =
        if params.overwrite_authorized && canon_dest.is_file() {
            Some(std::fs::read(&canon_dest).map_err(|e| {
                SchedulingToolError::new(
                    SchedulingErrorKind::ExportWriteFailure,
                    "EXPORT_BACKUP_READ_FAILED",
                    format!(
                        "Failed to snapshot existing destination '{}' prior to overwrite: {e}",
                        norm_out
                    ),
                )
            })?)
        } else {
            None
        };

    let written = write_export_artifact_atomic(
        &export_result,
        &canon_dest,
        params.overwrite_authorized,
        &protected_refs,
    )
    .map_err(map_export_write_error)?;

    let artifact_type = match params.format {
        PrimaveraExportFormat::Xer => ArtifactType::ScheduleXer,
        PrimaveraExportFormat::Pmxml => ArtifactType::SchedulePmxml,
    };
    let artifact_type_label = match artifact_type {
        ArtifactType::ScheduleXer => "ScheduleXer",
        ArtifactType::SchedulePmxml => "SchedulePmxml",
        _ => "Other",
    };

    let mut manifest_registered = false;
    let mut manifest_artifact_type = None;
    let mut registered_project_id = None;
    let mut registered_project_revision = None;

    if manifest_path.exists() || params.require_manifest_registration {
        let reg_res = register_primavera_manifest_checked(
            workspace,
            &manifest_path,
            &norm_out,
            artifact_type,
            &model,
        );
        match reg_res {
            Ok(Some((proj_id, proj_rev))) => {
                manifest_registered = true;
                manifest_artifact_type = Some(artifact_type_label.to_string());
                registered_project_id = Some(proj_id);
                registered_project_revision = Some(proj_rev);
            }
            Ok(None) => {
                rollback_exported_file(&canon_dest, previous_dest_bytes.as_deref());
                return Err(SchedulingToolError::new(
                    SchedulingErrorKind::ExportWriteFailure,
                    "PROJECT_MANIFEST_REQUIRED",
                    "Workspace 'manifest.json' disappeared before Primavera export registration; exported file rolled back.",
                ));
            }
            Err(err_msg) => {
                let rollback_note =
                    rollback_exported_file(&canon_dest, previous_dest_bytes.as_deref());
                return Err(SchedulingToolError::new(
                    SchedulingErrorKind::ExportWriteFailure,
                    "MANIFEST_REGISTRATION_FAILED",
                    format!("{err_msg} ({rollback_note})"),
                ));
            }
        }
    }

    let diagnostics: Vec<SchedulingDiagnostic> = export_result
        .manifest
        .diagnostics
        .iter()
        .map(export_diag_to_scheduling)
        .collect();

    let mut warnings: Vec<String> = export_result
        .manifest
        .diagnostics
        .iter()
        .filter(|d| d.severity == ExportDiagnosticSeverity::Warning)
        .map(|d| format!("[{}] {}", d.code, d.message))
        .collect();

    let base_format_note = match params.format {
        PrimaveraExportFormat::Xer => {
            "Primavera P6 XER export written atomically and post-write SHA-256 verified.".to_string()
        }
        PrimaveraExportFormat::Pmxml => {
            "Oracle Primavera P6 XML (PMXML <APIBusinessObjects>) export written atomically; NOT Microsoft Project XML.".to_string()
        }
    };
    let preview_artifact_written = params.mode == PrimaveraExportMode::Preview;
    let format_note = if preview_artifact_written {
        format!("PREVIEW DIAGNOSTIC ARTIFACT (NOT IMPORT-READY): {base_format_note}")
    } else {
        base_format_note
    };
    if preview_artifact_written {
        warnings.push(
            "[PREVIEW_WRITE] Mode=preview wrote a non-import-ready diagnostic artifact to workspace.".to_string(),
        );
    }
    if export_result.manifest.certification != ExportArtifactCertification::ImportReady {
        warnings.push(format!(
            "[CERTIFICATION:{:?}] Offline export cannot be certified ImportReady without genuine verified P6 artifacts / live M7.8 P6 verification.",
            export_result.manifest.certification
        ));
    }

    let outcome = if warnings.is_empty() {
        SchedulingOutcomeKind::Succeeded
    } else {
        SchedulingOutcomeKind::SucceededWithWarnings
    };

    let provenance = build_provenance_summary(
        &model,
        Some(model_sha256.clone()),
        None,
        None,
        model_file_opt.map(|(r, _)| r),
        None,
        format!(
            "{format_note} Export certification: {:?}. Manifest registered: {manifest_registered}.",
            export_result.manifest.certification
        ),
    );

    Ok(SchedulingToolResponse {
        schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
        success: true,
        operation: "cemp_schedule_primavera_export".to_string(),
        outcome,
        error_kind: None,
        error_code: None,
        error_message: None,
        result: Some(ExportPrimaveraFileData {
            output_file: norm_out,
            bytes_written: written.bytes_written,
            verified_sha256: written.verified_sha256,
            certification: export_result.manifest.certification,
            preview_artifact_written,
            format_note,
            manifest_registered,
            manifest_artifact_type,
            registered_project_id,
            registered_project_revision,
            manifest: export_result.manifest,
            validation_report: export_result.validation_report,
        }),
        diagnostics,
        provenance: Some(provenance),
        model_sha256: Some(model_sha256),
        revision: Some(model.revision.schedule_revision),
        warnings,
    })
}

pub fn handle_read_and_audit_schedule(
    workspace: &Path,
    params: &ReadAndAuditScheduleParams,
) -> Result<SchedulingToolResponse<ReadAndAuditScheduleData>, SchedulingToolError> {
    let limits = params.limits.clone().unwrap_or_default();
    enforce_request_bounds(params, &limits)?;

    let (source_label, raw_bytes): (Option<String>, Vec<u8>) =
        match (&params.xer_file, &params.xer_text) {
            (Some(_), Some(_)) => {
                return Err(SchedulingToolError::new(
                    SchedulingErrorKind::InvalidRequest,
                    "AMBIGUOUS_XER_INPUT",
                    "Provide either 'xer_file' OR 'xer_text', not both.",
                ));
            }
            (None, None) => {
                return Err(SchedulingToolError::new(
                    SchedulingErrorKind::MissingScheduleReference,
                    "MISSING_XER_INPUT",
                    "Either workspace-relative 'xer_file' or 'xer_text' is required.",
                ));
            }
            (Some(rel), None) => {
                let (norm, canon) = resolve_safe_read_file(workspace, rel)?;
                let bytes = read_bounded_workspace_bytes(&norm, &canon, limits.max_file_bytes)?;
                (Some(norm), bytes)
            }
            (None, Some(text)) => {
                let bytes = text.as_bytes().to_vec();
                if bytes.len() > limits.max_file_bytes {
                    return Err(SchedulingToolError::new(
                        SchedulingErrorKind::FileTooLarge,
                        "XER_TEXT_TOO_LARGE",
                        format!(
                            "Inline xer_text ({} bytes) exceeds limits.max_file_bytes ({} bytes)",
                            bytes.len(),
                            limits.max_file_bytes
                        ),
                    ));
                }
                (None, bytes)
            }
        };

    let source_sha256 = compute_xer_bytes_sha256(&raw_bytes);
    let xer_limits = XerSecurityLimits {
        max_file_bytes: limits.max_file_bytes,
        ..XerSecurityLimits::default()
    };
    let read_options = XerReadOptions {
        encoding: params.encoding,
        parse_mode: params.parse_mode,
        limits: xer_limits,
        selected_project_id: params.selected_project_id.clone(),
        compute_cpm_after_import: params.compute_cpm_after_import,
        imported_at: params.imported_at,
    };

    let doc = parse_xer_bytes(&raw_bytes, &read_options).map_err(map_xer_parse_error)?;

    if params.inventory_only {
        let inventory = build_xer_inventory_from_doc(&doc, params.encoding);
        let mut audit_report =
            audit_xer_document(&doc, read_options.selected_project_id.as_deref());
        let audit_issues_truncated = audit_report.issues.len() > limits.max_detail_items;
        if audit_issues_truncated {
            audit_report.issues.truncate(limits.max_detail_items);
        }
        let provenance_rec = XerImportProvenance::from_document(
            &doc,
            params.selected_project_id.clone(),
            None,
            None,
            params.imported_at,
        );
        return Ok(SchedulingToolResponse {
            schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
            success: true,
            operation: "cemp_schedule_xer_audit".to_string(),
            outcome: if inventory.encoding_ambiguous {
                SchedulingOutcomeKind::SucceededWithWarnings
            } else {
                SchedulingOutcomeKind::Succeeded
            },
            error_kind: None,
            error_code: None,
            error_message: None,
            result: Some(ReadAndAuditScheduleData {
                selected_p6_proj_id: params.selected_project_id.clone().unwrap_or_default(),
                source_sha256,
                byte_len: doc.byte_len,
                detected_encoding: doc.detected_encoding,
                p6_reference_separation_note: provenance_rec.authority_boundary_note.clone(),
                inventory: Some(inventory),
                audit_report,
                import_provenance: provenance_rec,
                audit_issues_truncated,
                mapped_model: None,
                recalculated_cpm: None,
            }),
            diagnostics: Vec::new(),
            provenance: None,
            model_sha256: None,
            revision: None,
            warnings: doc.encoding_warnings.clone(),
        });
    }

    let mapping = match map_xer_to_schedule_model(&doc, &read_options) {
        Ok(m) => m,
        Err(err) => {
            let partial_audit =
                audit_xer_document(&doc, read_options.selected_project_id.as_deref());
            return Err(map_xer_mapping_error(err, partial_audit));
        }
    };

    enforce_model_collection_limits(&mapping.model, &limits)?;

    let model_sha256 = mapping.model.canonical_sha256().map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "MAPPED_MODEL_HASH_FAILED",
            e.to_string(),
        )
    })?;

    let mut audit_report = mapping.audit.clone();
    let audit_issues_truncated = audit_report.issues.len() > limits.max_detail_items;
    if audit_issues_truncated {
        audit_report.issues.truncate(limits.max_detail_items);
    }

    let diagnostics: Vec<SchedulingDiagnostic> = audit_report
        .issues
        .iter()
        .map(|issue| SchedulingDiagnostic {
            severity: format!("{:?}", issue.severity).to_lowercase(),
            code: issue.code.clone(),
            entity_type: issue.table.clone(),
            entity_id: issue.entity_id.clone(),
            field: issue.field.clone(),
            message: issue.message.clone(),
        })
        .collect();

    let warnings: Vec<String> = audit_report
        .issues
        .iter()
        .filter(|i| matches!(i.severity, cemp_primavera::XerAuditSeverity::Warning))
        .map(|i| format!("[{}] {}", i.code, i.message))
        .collect();

    let recalculated_cpm = mapping.recalculated_cpm.as_ref().map(|cpm_out| {
        summarize_cpm_output(
            &mapping.model,
            cpm_out,
            params.include_cpm_activity_details,
            limits.max_detail_items,
        )
    });

    let provenance = build_provenance_summary(
        &mapping.model,
        Some(model_sha256.clone()),
        recalculated_cpm
            .as_ref()
            .map(|c| c.canonical_result_sha256.clone()),
        None,
        source_label,
        Some(source_sha256.clone()),
        "Read-only Primavera P6 XER import & audit. P6 dates/floats remain in adapter_extensions/external_reference_notes; never auto-approved or EngineeringChecked.",
    );

    let outcome = if audit_report.counts.error > 0 || audit_report.counts.fatal > 0 {
        SchedulingOutcomeKind::SucceededWithWarnings
    } else if warnings.is_empty() {
        SchedulingOutcomeKind::Succeeded
    } else {
        SchedulingOutcomeKind::SucceededWithWarnings
    };

    Ok(SchedulingToolResponse {
        schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
        success: true,
        operation: "cemp_schedule_xer_audit".to_string(),
        outcome,
        error_kind: None,
        error_code: None,
        error_message: None,
        result: Some(ReadAndAuditScheduleData {
            selected_p6_proj_id: mapping.selected_p6_proj_id,
            source_sha256,
            byte_len: doc.byte_len,
            detected_encoding: doc.detected_encoding,
            p6_reference_separation_note: mapping.provenance.authority_boundary_note.clone(),
            inventory: None,
            audit_report,
            import_provenance: mapping.provenance,
            audit_issues_truncated,
            mapped_model: if params.include_mapped_model {
                Some(mapping.model)
            } else {
                None
            },
            recalculated_cpm,
        }),
        diagnostics,
        provenance: Some(provenance),
        model_sha256: Some(model_sha256),
        revision: Some(0),
        warnings,
    })
}

fn register_primavera_manifest_checked(
    workspace: &Path,
    manifest_path: &Path,
    norm_out: &str,
    artifact_type: ArtifactType,
    model: &ScheduleModel,
) -> Result<Option<(String, u64)>, String> {
    if !manifest_path.is_file() {
        return Ok(None);
    }
    let loaded = ArtifactManifest::load_from_file(manifest_path).map_err(|e| {
        format!("Failed to load workspace manifest.json for Primavera registration: {e}")
    })?;
    if let Some(ref model_pid) = model.revision.cemp_project_id {
        if model_pid != &loaded.project_id {
            return Err(format!(
                "Manifest project_id '{}' mismatch vs model '{}'.",
                loaded.project_id, model_pid
            ));
        }
    }
    if let Some(model_rev) = model.revision.cemp_project_revision {
        if model_rev != loaded.project_revision {
            return Err(format!(
                "Manifest project_revision {} mismatch vs model {}.",
                loaded.project_revision, model_rev
            ));
        }
    }
    let committed =
        ArtifactManifest::register_artifact_with_lock(workspace, norm_out, artifact_type)
            .map_err(|e: ManifestError| format!("ArtifactManifest registration failed: {e}"))?;
    if !committed {
        return Ok(None);
    }
    let verified = ArtifactManifest::load_from_file(manifest_path)
        .map_err(|e| format!("Failed to re-read manifest.json after commit: {e}"))?;
    Ok(Some((verified.project_id, verified.project_revision)))
}

fn rollback_exported_file(dest: &Path, previous_bytes: Option<&[u8]>) -> String {
    match previous_bytes {
        Some(prev) => match write_file_atomically(dest, prev) {
            Ok(()) => "rolled back destination to pre-overwrite bytes".to_string(),
            Err(e) => format!("rollback restore failed: {e}"),
        },
        None => match std::fs::remove_file(dest) {
            Ok(()) => "removed uncommitted output file during rollback".to_string(),
            Err(e) => format!("rollback delete failed: {e}"),
        },
    }
}

fn resolve_optional_json_input<T: for<'de> Deserialize<'de> + Clone>(
    workspace: &Path,
    inline_val: Option<&T>,
    file_rel: Option<&str>,
    label: &str,
    limits: &SchedulingMcpLimits,
) -> Result<(Option<T>, Option<PathBuf>), SchedulingToolError> {
    match (inline_val, file_rel) {
        (Some(_), Some(_)) => Err(SchedulingToolError::new(
            SchedulingErrorKind::InvalidRequest,
            "AMBIGUOUS_OPTIONAL_INPUT",
            format!("Provide either inline '{label}' OR '{label}_file', not both."),
        )),
        (Some(val), None) => Ok((Some(val.clone()), None)),
        (None, Some(rel)) => {
            let (norm, canon) = resolve_safe_read_file(workspace, rel)?;
            let bytes = read_bounded_workspace_bytes(&norm, &canon, limits.max_file_bytes)?;
            let text = std::str::from_utf8(&bytes).map_err(|_| {
                SchedulingToolError::new(
                    SchedulingErrorKind::InvalidRequest,
                    "JSON_FILE_INVALID_UTF8",
                    format!("File '{norm}' is not valid UTF-8 JSON"),
                )
            })?;
            enforce_json_nesting_depth(text, limits.max_json_depth).map_err(|e| {
                SchedulingToolError::new(
                    SchedulingErrorKind::ResourceLimitExceeded,
                    "JSON_FILE_DEPTH_EXCEEDED",
                    format!("File '{norm}': {e}"),
                )
            })?;
            let parsed: T = serde_json::from_str(text).map_err(|e| {
                SchedulingToolError::new(
                    SchedulingErrorKind::InvalidRequest,
                    "JSON_FILE_SCHEMA_ERROR",
                    format!("Failed to parse '{norm}' for '{label}': {e}"),
                )
            })?;
            Ok((Some(parsed), Some(canon)))
        }
        (None, None) => Ok((None, None)),
    }
}

fn resolve_xer_template_input(
    workspace: &Path,
    tpl_in: &ExportTemplateInput,
    target_version: &PrimaveraExportVersion,
    limits: &SchedulingMcpLimits,
) -> Result<(XerTemplateSpec, Option<PathBuf>), SchedulingToolError> {
    if tpl_in.use_synthetic_test_template {
        if tpl_in.template_file.is_some() {
            return Err(SchedulingToolError::new(
                SchedulingErrorKind::InvalidRequest,
                "AMBIGUOUS_TEMPLATE_INPUT",
                "Provide either 'template.template_file' OR 'template.use_synthetic_test_template = true', not both.",
            ));
        }
        return Ok((build_synthetic_test_xer_template(target_version), None));
    }

    let rel = tpl_in.template_file.as_deref().ok_or_else(|| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidRequest,
            "MISSING_TEMPLATE_FILE",
            "Specify 'template.template_file' or set 'template.use_synthetic_test_template = true'.",
        )
    })?;
    let (norm, canon) = resolve_safe_read_file(workspace, rel)?;
    let bytes = read_bounded_workspace_bytes(&norm, &canon, limits.max_file_bytes)?;
    let computed_sha = compute_bytes_sha256(&bytes);
    let expected_sha = tpl_in.expected_sha256.clone().unwrap_or(computed_sha);

    let spec = XerTemplateSpec {
        raw_bytes: bytes,
        expected_sha256: expected_sha,
        expected_version: target_version.clone(),
        origin: tpl_in
            .origin
            .unwrap_or(XerTemplateOrigin::SyntheticTestTemplate),
        description: tpl_in
            .description
            .clone()
            .unwrap_or_else(|| format!("Workspace XER template '{norm}'")),
    };
    Ok((spec, Some(canon)))
}

fn export_diag_to_scheduling(d: &PrimaveraExportDiagnostic) -> SchedulingDiagnostic {
    SchedulingDiagnostic {
        severity: match d.severity {
            ExportDiagnosticSeverity::Info => "info",
            ExportDiagnosticSeverity::Warning => "warning",
            ExportDiagnosticSeverity::Error => "error",
            ExportDiagnosticSeverity::Blocking => "error",
        }
        .to_string(),
        code: d.code.clone(),
        entity_type: d.entity_kind.clone(),
        entity_id: d.entity_id.clone(),
        field: d.field.clone(),
        message: d.message.clone(),
    }
}

fn classify_blocked_export_diagnostics(diags: &[PrimaveraExportDiagnostic]) -> SchedulingErrorKind {
    for d in diags {
        if d.code.contains("STALE")
            || d.code.contains("PROVENANCE_MISMATCH")
            || d.code.contains("PROVENANCEMISMATCH")
        {
            return SchedulingErrorKind::StaleApproval;
        }
        if d.code.contains("REVIEW") || d.code.contains("ELIGIB") || d.code.contains("APPROVAL") {
            return SchedulingErrorKind::HumanReviewRequired;
        }
        if d.code.contains("XSD") {
            return SchedulingErrorKind::PmxmlSchemaUnavailable;
        }
    }
    SchedulingErrorKind::ExportCompatibilityBlocked
}

fn map_xer_export_error(
    err: XerExportError,
    model: &ScheduleModel,
    model_sha256: String,
    source_file: Option<String>,
) -> SchedulingToolError {
    let prov = build_provenance_summary(
        model,
        Some(model_sha256.clone()),
        None,
        None,
        source_file,
        None,
        "Primavera XER export refused by governance/validation gate; no output file was written.",
    );
    match err {
        XerExportError::Template(e) => SchedulingToolError::new(
            SchedulingErrorKind::XerTemplateValidationFailure,
            "XER_TEMPLATE_ERROR",
            e.to_string(),
        )
        .with_provenance(
            Some(prov),
            Some(model_sha256),
            Some(model.revision.schedule_revision),
        ),
        XerExportError::Blocked {
            summary,
            report,
            diagnostics,
            ..
        } => {
            let kind = classify_blocked_export_diagnostics(&diagnostics);
            let mapped_diags: Vec<SchedulingDiagnostic> =
                diagnostics.iter().map(export_diag_to_scheduling).collect();
            SchedulingToolError::new(kind, "PRIMAVERA_XER_EXPORT_BLOCKED", summary)
                .with_diagnostics(mapped_diags)
                .with_provenance(
                    Some(prov),
                    Some(model_sha256),
                    Some(model.revision.schedule_revision),
                )
                .with_partial_result(&*report)
        }
        XerExportError::Internal(msg) => SchedulingToolError::new(
            SchedulingErrorKind::InternalServerError,
            "XER_EXPORT_INTERNAL_ERROR",
            msg,
        )
        .with_provenance(
            Some(prov),
            Some(model_sha256),
            Some(model.revision.schedule_revision),
        ),
    }
}

fn map_pmxml_export_error(
    err: PmxmlExportError,
    model: &ScheduleModel,
    model_sha256: String,
    source_file: Option<String>,
) -> SchedulingToolError {
    let prov = build_provenance_summary(
        model,
        Some(model_sha256.clone()),
        None,
        None,
        source_file,
        None,
        "Primavera PMXML export refused by governance/validation gate; no output file was written.",
    );
    match err {
        PmxmlExportError::Blocked {
            summary,
            report,
            diagnostics,
            ..
        } => {
            let kind = classify_blocked_export_diagnostics(&diagnostics);
            let mapped_diags: Vec<SchedulingDiagnostic> =
                diagnostics.iter().map(export_diag_to_scheduling).collect();
            SchedulingToolError::new(kind, "PRIMAVERA_PMXML_EXPORT_BLOCKED", summary)
                .with_diagnostics(mapped_diags)
                .with_provenance(
                    Some(prov),
                    Some(model_sha256),
                    Some(model.revision.schedule_revision),
                )
                .with_partial_result(&*report)
        }
        PmxmlExportError::Internal(msg) => SchedulingToolError::new(
            SchedulingErrorKind::InternalServerError,
            "PMXML_EXPORT_INTERNAL_ERROR",
            msg,
        )
        .with_provenance(
            Some(prov),
            Some(model_sha256),
            Some(model.revision.schedule_revision),
        ),
    }
}

fn map_export_write_error(err: ExportFileWriteError) -> SchedulingToolError {
    let kind = match &err {
        ExportFileWriteError::InvalidDestination { .. } => SchedulingErrorKind::InvalidFilePath,
        ExportFileWriteError::ProtectedSourcePath(_) => {
            SchedulingErrorKind::WorkspaceBoundaryViolation
        }
        ExportFileWriteError::DestinationAlreadyExists(_) => {
            SchedulingErrorKind::ExportWriteFailure
        }
        ExportFileWriteError::Io(_) | ExportFileWriteError::PostWriteDigestMismatch { .. } => {
            SchedulingErrorKind::ExportWriteFailure
        }
    };
    SchedulingToolError::new(kind, "EXPORT_FILE_WRITE_FAILED", err.to_string())
}

fn map_xer_parse_error(err: XerParseError) -> SchedulingToolError {
    let msg = err.to_string();
    let kind = match &err {
        XerParseError::Encoding(_) => SchedulingErrorKind::XerParseFailure,
        XerParseError::SecurityLimitExceeded { .. }
        | XerParseError::LineTooLong { .. }
        | XerParseError::ParsedSizeLimitExceeded { .. } => {
            SchedulingErrorKind::ResourceLimitExceeded
        }
        _ => SchedulingErrorKind::XerParseFailure,
    };
    SchedulingToolError::new(kind, "XER_PARSE_FAILED", msg)
}

fn map_xer_mapping_error(
    err: XerMappingError,
    partial_audit: XerScheduleAuditReport,
) -> SchedulingToolError {
    let kind = match &err {
        XerMappingError::AmbiguousMultiProject { .. } => {
            SchedulingErrorKind::ProjectSelectionRequired
        }
        XerMappingError::SelectedProjectNotFound { .. } => SchedulingErrorKind::InvalidRequest,
        XerMappingError::MissingProjectTable
        | XerMappingError::MissingProjectId
        | XerMappingError::InvalidCanonicalModel(_) => {
            SchedulingErrorKind::ReferentialIntegrityFailure
        }
    };
    SchedulingToolError::new(kind, "XER_MAPPING_FAILED", err.to_string())
        .with_partial_result(&partial_audit)
}

pub fn handle_read_and_audit_pmxml(
    workspace: &Path,
    params: &ReadAndAuditPmxmlParams,
) -> Result<SchedulingToolResponse<ReadAndAuditPmxmlData>, SchedulingToolError> {
    let limits = params.limits.clone().unwrap_or_default();
    enforce_request_bounds(params, &limits)?;

    let (source_label, raw_bytes): (Option<String>, Vec<u8>) =
        match (&params.pmxml_file, &params.pmxml_text) {
            (Some(_), Some(_)) => {
                return Err(SchedulingToolError::new(
                    SchedulingErrorKind::InvalidRequest,
                    "AMBIGUOUS_PMXML_INPUT",
                    "Provide either 'pmxml_file' OR 'pmxml_text', not both.",
                ));
            }
            (None, None) => {
                return Err(SchedulingToolError::new(
                    SchedulingErrorKind::MissingScheduleReference,
                    "MISSING_PMXML_INPUT",
                    "Either workspace-relative 'pmxml_file' or 'pmxml_text' is required.",
                ));
            }
            (Some(rel), None) => {
                let (norm, canon) = resolve_safe_read_file(workspace, rel)?;
                let bytes = read_bounded_workspace_bytes(&norm, &canon, limits.max_file_bytes)?;
                (Some(norm), bytes)
            }
            (None, Some(text)) => {
                let bytes = text.as_bytes().to_vec();
                if bytes.len() > limits.max_file_bytes {
                    return Err(SchedulingToolError::new(
                        SchedulingErrorKind::FileTooLarge,
                        "PMXML_TEXT_TOO_LARGE",
                        format!(
                            "Inline pmxml_text ({} bytes) exceeds limits.max_file_bytes ({} bytes)",
                            bytes.len(),
                            limits.max_file_bytes
                        ),
                    ));
                }
                (None, bytes)
            }
        };

    let pmxml_limits = PmxmlSecurityLimits {
        max_file_bytes: limits.max_file_bytes,
        ..PmxmlSecurityLimits::default()
    };

    if params.inventory_only {
        let inv =
            inspect_pmxml_inventory(&raw_bytes, &pmxml_limits).map_err(map_pmxml_parse_error)?;
        return Ok(SchedulingToolResponse {
            schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
            success: true,
            operation: "cemp_schedule_pmxml_audit".to_string(),
            outcome: SchedulingOutcomeKind::Succeeded,
            error_kind: None,
            error_code: None,
            error_message: None,
            result: Some(ReadAndAuditPmxmlData {
                source_sha256: inv.source_sha256.clone(),
                byte_len: inv.byte_len,
                inventory: Some(inv),
                audit_report: None,
                import_provenance: None,
                mapped_model: None,
                recalculated_cpm: None,
            }),
            diagnostics: Vec::new(),
            provenance: None,
            model_sha256: None,
            revision: None,
            warnings: Vec::new(),
        });
    }

    let local_xsd_bytes = if let Some(ref xsd_rel) = params.xsd_file {
        let (norm, canon) = resolve_safe_read_file(workspace, xsd_rel)?;
        Some(read_bounded_workspace_bytes(
            &norm,
            &canon,
            limits.max_file_bytes,
        )?)
    } else {
        None
    };

    let read_opts = PmxmlReadOptions {
        limits: pmxml_limits,
        selected_project_id: params.selected_project_id.clone(),
        compute_cpm_after_import: params.compute_cpm_after_import,
        local_xsd_bytes,
        imported_at: params.imported_at,
    };

    let res = read_and_map_pmxml_bytes(&raw_bytes, &read_opts).map_err(|err| match err {
        PmxmlReadError::Parse(e) => map_pmxml_parse_error(e),
        PmxmlReadError::Mapping(e) => {
            let kind = match &e {
                PmxmlMappingError::AmbiguousMultiProject { .. } => {
                    SchedulingErrorKind::ProjectSelectionRequired
                }
                PmxmlMappingError::SelectedProjectNotFound { .. } => {
                    SchedulingErrorKind::InvalidRequest
                }
                PmxmlMappingError::MissingProject | PmxmlMappingError::InvalidCanonicalModel(_) => {
                    SchedulingErrorKind::ReferentialIntegrityFailure
                }
            };
            SchedulingToolError::new(kind, "PMXML_MAPPING_FAILED", e.to_string())
        }
    })?;

    enforce_model_collection_limits(&res.model, &limits)?;

    let model_sha256 = res.model.canonical_sha256().map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "MAPPED_MODEL_HASH_FAILED",
            e.to_string(),
        )
    })?;

    let recalculated_cpm = res.recalculated_cpm.as_ref().map(|cpm_out| {
        summarize_cpm_output(
            &res.model,
            cpm_out,
            params.include_cpm_activity_details,
            limits.max_detail_items,
        )
    });

    let diagnostics: Vec<SchedulingDiagnostic> = res
        .audit
        .diagnostics
        .iter()
        .map(|issue| SchedulingDiagnostic {
            severity: format!("{:?}", issue.severity).to_lowercase(),
            code: issue.code.clone(),
            entity_type: issue.table.clone(),
            entity_id: issue.entity_id.clone(),
            field: issue.field.clone(),
            message: issue.message.clone(),
        })
        .collect();

    let warnings: Vec<String> = res
        .audit
        .diagnostics
        .iter()
        .filter(|i| {
            matches!(
                i.severity,
                cemp_primavera::XerAuditSeverity::Warning | cemp_primavera::XerAuditSeverity::Error
            )
        })
        .map(|i| format!("[{}] {}", i.code, i.message))
        .collect();

    let provenance = build_provenance_summary(
        &res.model,
        Some(model_sha256.clone()),
        recalculated_cpm
            .as_ref()
            .map(|c| c.canonical_result_sha256.clone()),
        None,
        source_label,
        Some(res.provenance.source_sha256.clone()),
        "Read-only Oracle Primavera P6 PMXML import & audit. Host dates/floats are never placed into calculation_results.",
    );

    let outcome = if res.audit.is_valid && warnings.is_empty() {
        SchedulingOutcomeKind::Succeeded
    } else {
        SchedulingOutcomeKind::SucceededWithWarnings
    };

    Ok(SchedulingToolResponse {
        schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
        success: true,
        operation: "cemp_schedule_pmxml_audit".to_string(),
        outcome,
        error_kind: None,
        error_code: None,
        error_message: None,
        result: Some(ReadAndAuditPmxmlData {
            source_sha256: res.provenance.source_sha256.clone(),
            byte_len: res.provenance.byte_len,
            inventory: None,
            audit_report: Some(res.audit),
            import_provenance: Some(res.provenance),
            mapped_model: if params.include_mapped_model {
                Some(res.model)
            } else {
                None
            },
            recalculated_cpm,
        }),
        diagnostics,
        provenance: Some(provenance),
        model_sha256: Some(model_sha256),
        revision: Some(0),
        warnings,
    })
}

fn map_pmxml_parse_error(err: PmxmlParseError) -> SchedulingToolError {
    let kind = match &err {
        PmxmlParseError::FileTooLarge { .. }
        | PmxmlParseError::DepthLimitExceeded { .. }
        | PmxmlParseError::ElementLimitExceeded { .. }
        | PmxmlParseError::StringLimitExceeded { .. } => SchedulingErrorKind::ResourceLimitExceeded,
        _ => SchedulingErrorKind::InvalidRequest,
    };
    SchedulingToolError::new(kind, "PMXML_PARSE_FAILED", err.to_string())
}
