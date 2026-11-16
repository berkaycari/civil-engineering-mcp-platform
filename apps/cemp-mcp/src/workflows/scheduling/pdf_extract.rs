//! MCP handler for `cemp_schedule_pdf_extract` (H6.3 PDF-to-Schedule extraction & review materialization).

use super::{
    build_provenance_summary, encode_tool_outcome, enforce_request_bounds,
    read_bounded_workspace_bytes, resolve_safe_read_file, resolve_safe_write_file,
    SchedulingDiagnostic, SchedulingErrorKind, SchedulingMcpLimits, SchedulingOutcomeKind,
    SchedulingToolError, SchedulingToolResponse, SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION,
};
use cemp_project::security::write_file_atomically;
use cemp_python_runtime::PythonWorkerManager;
use cemp_schedule::{
    check_schedule_export_eligibility, compute_bytes_sha256, enforce_json_nesting_depth,
    materialize_extraction_draft, validate_extraction_batch, verify_source_document_bytes,
    ExportEligibilityReport, ExtractionBatch, ExtractionLimits, ExtractionValidationReport,
    HumanReviewRecord, MaterializationConfig, MaterializationReport, MaterializationStatus,
    ProjectId, ScheduleAuthorityStatus,
};
use rmcp::{model::CallToolResult, ErrorData as McpError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Input parameters for `cemp_schedule_pdf_extract`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractPdfScheduleParams {
    /// Workspace-relative path to the source PDF schedule document.
    pub pdf_file: String,
    /// Optional workspace-relative path where the extracted `cemp.schedule.extraction_batch.v1` JSON is saved atomically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_batch_file: Option<String>,
    /// Optional workspace-relative path where a materialized `ScheduleModel` JSON is saved atomically when `materialize_model=true` and materialization succeeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schedule_model_file: Option<String>,
    /// Must be `true` to replace an existing `output_batch_file` or `output_schedule_model_file` (default `false`).
    #[serde(default)]
    pub overwrite_authorized: bool,
    /// Optional explicit extraction batch ID (`ext-...`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_id: Option<String>,
    /// Optional explicit source document ID (`doc-...`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_document_id: Option<String>,
    /// Optional target project ID used during draft materialization (defaults to `"PRJ-PDF-01"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    /// Optional project code used in the extracted project header (defaults to `"PDF-PRJ-01"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_code: Option<String>,
    /// Optional project name used in the extracted project header.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// Optional ISO-8601 project start date (`YYYY-MM-DD`, defaults to `"2026-03-02"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_start: Option<String>,
    /// Optional ISO-4217 base currency code (defaults to `"USD"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_currency: Option<String>,
    /// Optional IANA time zone identifier (defaults to `"UTC"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
    /// Optional working hours per day used when converting day durations (defaults to `8`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_workday_hours: Option<u32>,
    /// Target schedule revision number when materializing a `ScheduleModel` (defaults to `1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision_number: Option<u64>,
    /// Optional inline `HumanReviewRecord` (`cemp.schedule.human_review.v1`) to adjudicate/approve extracted candidates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_review: Option<HumanReviewRecord>,
    /// Optional workspace-relative path to a `HumanReviewRecord` JSON file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_review_file: Option<String>,
    /// When `true` (or when `human_review` / `output_schedule_model_file` is supplied), attempts to materialize a canonical `ScheduleModel` and evaluates Primavera export eligibility.
    #[serde(default)]
    pub materialize_model: bool,
    /// Optional security/resource bounds override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SchedulingMcpLimits>,
}

/// Structured output returned by `cemp_schedule_pdf_extract`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractPdfScheduleData {
    pub pdf_file: String,
    pub verified_pdf_sha256: String,
    pub page_count: u32,
    pub tables_inspected: u32,
    pub activity_candidate_count: usize,
    pub dependency_candidate_count: usize,
    pub wbs_candidate_count: usize,
    pub extraction_batch_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_batch_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schedule_model_file: Option<String>,
    pub extraction_batch: ExtractionBatch,
    pub extraction_validation: ExtractionValidationReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub materialization: Option<MaterializationReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_eligibility: Option<ExportEligibilityReport>,
}

fn resolve_optional_human_review(
    workspace: &Path,
    inline: Option<&HumanReviewRecord>,
    file_rel: Option<&str>,
    limits: &SchedulingMcpLimits,
) -> Result<(Option<HumanReviewRecord>, Option<PathBuf>), SchedulingToolError> {
    match (inline, file_rel) {
        (Some(_), Some(_)) => Err(SchedulingToolError::new(
            SchedulingErrorKind::InvalidRequest,
            "AMBIGUOUS_HUMAN_REVIEW_SOURCE",
            "Specify either inline 'human_review' or 'human_review_file', not both.",
        )),
        (Some(v), None) => Ok((Some(v.clone()), None)),
        (None, Some(rel)) => {
            let (norm, safe_path) = resolve_safe_read_file(workspace, rel)?;
            let canon = std::fs::canonicalize(&safe_path).unwrap_or_else(|_| safe_path.clone());
            let bytes = read_bounded_workspace_bytes(&norm, &safe_path, limits.max_file_bytes)?;
            let raw = std::str::from_utf8(&bytes).map_err(|e| {
                SchedulingToolError::new(
                    SchedulingErrorKind::InvalidRequest,
                    "INVALID_UTF8_FILE",
                    format!("File '{rel}' is not valid UTF-8: {e}"),
                )
            })?;
            enforce_json_nesting_depth(raw, limits.max_json_depth).map_err(|e| {
                SchedulingToolError::new(
                    SchedulingErrorKind::ResourceLimitExceeded,
                    "JSON_DEPTH_EXCEEDED",
                    e.to_string(),
                )
            })?;
            let ext_limits = ExtractionLimits {
                max_json_depth: limits.max_json_depth,
                ..ExtractionLimits::default()
            };
            let parsed = HumanReviewRecord::from_json_str(raw, &ext_limits).map_err(|e| {
                SchedulingToolError::new(
                    SchedulingErrorKind::InvalidRequest,
                    "INVALID_HUMAN_REVIEW_JSON",
                    format!("Failed to parse 'human_review_file' ('{rel}'): {e}"),
                )
            })?;
            Ok((Some(parsed), Some(canon)))
        }
        (None, None) => Ok((None, None)),
    }
}

pub async fn handle_extract_pdf_schedule(
    workspace: &Path,
    python_manager: &PythonWorkerManager,
    params: &ExtractPdfScheduleParams,
) -> Result<SchedulingToolResponse<ExtractPdfScheduleData>, SchedulingToolError> {
    let limits = params.limits.clone().unwrap_or_default();
    enforce_request_bounds(params, &limits)?;

    let (pdf_norm, safe_pdf_path) = resolve_safe_read_file(workspace, &params.pdf_file)?;
    let pdf_canon = std::fs::canonicalize(&safe_pdf_path).unwrap_or_else(|_| safe_pdf_path.clone());
    let raw_pdf_bytes =
        read_bounded_workspace_bytes(&pdf_norm, &safe_pdf_path, limits.max_file_bytes)?;
    if raw_pdf_bytes.is_empty() {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::InvalidRequest,
            "ERR_EMPTY_PDF",
            format!("Input PDF file '{}' is empty (0 bytes).", params.pdf_file),
        ));
    }
    let rust_pdf_sha256 = compute_bytes_sha256(&raw_pdf_bytes);

    let (review_opt, review_canon) = resolve_optional_human_review(
        workspace,
        params.human_review.as_ref(),
        params.human_review_file.as_deref(),
        &limits,
    )?;

    let mut protected_paths = vec![pdf_canon];
    if let Some(rc) = review_canon {
        protected_paths.push(rc);
    }

    let resolved_batch_out = if let Some(ref rel_batch) = params.output_batch_file {
        let prot_refs: Vec<&Path> = protected_paths.iter().map(|p| p.as_path()).collect();
        let (norm_batch, out_path) = resolve_safe_write_file(
            workspace,
            rel_batch,
            params.overwrite_authorized,
            &prot_refs,
        )?;
        protected_paths.push(out_path.clone());
        Some((norm_batch, out_path))
    } else {
        None
    };

    let resolved_model_out = if let Some(ref rel_model) = params.output_schedule_model_file {
        let prot_refs: Vec<&Path> = protected_paths.iter().map(|p| p.as_path()).collect();
        let (norm_model, out_path) = resolve_safe_write_file(
            workspace,
            rel_model,
            params.overwrite_authorized,
            &prot_refs,
        )?;
        Some((norm_model, out_path))
    } else {
        None
    };

    let mut worker_payload = json!({
        "workspace_root": workspace.to_string_lossy().to_string(),
        "input_file": params.pdf_file,
    });
    if let Some(obj) = worker_payload.as_object_mut() {
        if let Some(ref v) = params.extraction_id {
            obj.insert("extraction_id".to_string(), Value::String(v.clone()));
        }
        if let Some(ref v) = params.source_document_id {
            obj.insert("source_document_id".to_string(), Value::String(v.clone()));
        }
        if let Some(ref v) = params.project_code {
            obj.insert("project_code".to_string(), Value::String(v.clone()));
        }
        if let Some(ref v) = params.project_name {
            obj.insert("project_name".to_string(), Value::String(v.clone()));
        }
        if let Some(ref v) = params.project_start {
            obj.insert("project_start".to_string(), Value::String(v.clone()));
        }
        if let Some(ref v) = params.base_currency {
            obj.insert("base_currency".to_string(), Value::String(v.clone()));
        }
        if let Some(ref v) = params.time_zone {
            obj.insert("time_zone".to_string(), Value::String(v.clone()));
        }
        if let Some(v) = params.default_workday_hours {
            obj.insert("default_workday_hours".to_string(), json!(v));
        }
    }

    let py_res = python_manager
        .execute("cemp.pdf.extract_schedule_candidates.v1", worker_payload)
        .await
        .map_err(|e| {
            let kind = if e.code.contains("DEPENDENCY") || e.message.contains("DEPENDENCY_MISSING")
            {
                SchedulingErrorKind::UnsupportedOperation
            } else {
                SchedulingErrorKind::InvalidRequest
            };
            SchedulingToolError::new(kind, e.code, e.message)
        })?;

    let raw_batch_val = py_res.result.get("extraction_batch").ok_or_else(|| {
        SchedulingToolError::new(
            SchedulingErrorKind::InternalServerError,
            "MISSING_EXTRACTION_BATCH_IN_WORKER_RESPONSE",
            "Python PDF worker response omitted 'extraction_batch' payload.",
        )
    })?;
    let raw_batch_str = serde_json::to_string_pretty(raw_batch_val).map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InternalServerError,
            "BATCH_SERIALIZATION_FAILED",
            e.to_string(),
        )
    })?;

    let ext_limits = ExtractionLimits {
        max_json_depth: limits.max_json_depth,
        max_activities: limits.max_activities,
        max_wbs_nodes: limits.max_wbs,
        max_dependencies: limits.max_dependencies,
        max_calendars: limits.max_calendars,
        max_resources: limits.max_resources,
        max_resource_assignments: limits.max_resource_assignments,
        max_constraints: limits.max_constraints,
        ..ExtractionLimits::default()
    };

    let batch = ExtractionBatch::from_json_str(&raw_batch_str, &ext_limits).map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "INVALID_EXTRACTION_BATCH_SCHEMA",
            format!("Extracted batch failed Rust canonical schema validation: {e}"),
        )
    })?;

    // Verify source document byte SHA-256 independently in Rust
    let Some(first_doc) = batch.source_documents.first() else {
        return Err(SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "MISSING_SOURCE_DOCUMENT_DESCRIPTOR",
            "Extracted batch contains no source_documents descriptor.",
        ));
    };
    verify_source_document_bytes(first_doc, &raw_pdf_bytes).map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "SOURCE_PDF_HASH_MISMATCH",
            e.to_string(),
        )
    })?;

    let batch_sha256 = batch.canonical_sha256().map_err(|e| {
        SchedulingToolError::new(
            SchedulingErrorKind::InvalidSchedule,
            "EXTRACTION_BATCH_HASH_FAILED",
            e.to_string(),
        )
    })?;

    if let Some((_, ref batch_out_path)) = resolved_batch_out {
        write_file_atomically(batch_out_path, raw_batch_str.as_bytes()).map_err(|e| {
            SchedulingToolError::new(
                SchedulingErrorKind::ExportWriteFailure,
                "BATCH_FILE_WRITE_FAILED",
                format!(
                    "Failed to write extraction batch JSON to '{}': {e}",
                    batch_out_path.display()
                ),
            )
        })?;
    }

    let val_report = validate_extraction_batch(&batch, &ext_limits);
    let mut diagnostics: Vec<SchedulingDiagnostic> = val_report
        .issues
        .iter()
        .map(|iss| SchedulingDiagnostic {
            code: iss.code.clone(),
            severity: format!("{:?}", iss.severity).to_ascii_lowercase(),
            entity_type: None,
            entity_id: iss
                .extraction_item_id
                .as_ref()
                .map(|id| id.as_str().to_string()),
            field: Some(iss.field_path.clone()),
            message: iss.message.clone(),
        })
        .collect();

    let should_materialize =
        params.materialize_model || review_opt.is_some() || resolved_model_out.is_some();

    let mut materialization_opt: Option<MaterializationReport> = None;
    let mut eligibility_opt: Option<ExportEligibilityReport> = None;
    let mut model_written_rel: Option<String> = None;
    let mut provenance_summary = None;
    let mut materialized_model_sha: Option<String> = None;
    let mut materialized_revision: Option<u64> = None;

    if should_materialize {
        let project_id = match &params.project_id {
            Some(pid) => pid.clone(),
            None => ProjectId::new("PRJ-PDF-01").map_err(|e| {
                SchedulingToolError::new(
                    SchedulingErrorKind::InvalidRequest,
                    "INVALID_PROJECT_ID",
                    e.to_string(),
                )
            })?,
        };
        let rev_num = params.revision_number.unwrap_or(1);
        let mat_config = MaterializationConfig {
            project_id: project_id.clone(),
            revision_number: rev_num,
            model_version: Some(project_id.as_str().to_string()),
            limits: ext_limits.clone(),
        };

        let mut mat_report = materialize_extraction_draft(&batch, review_opt.as_ref(), &mat_config);

        for d_msg in &mat_report.diagnostics {
            diagnostics.push(SchedulingDiagnostic {
                code: "MATERIALIZATION_DIAGNOSTIC".to_string(),
                severity: "warning".to_string(),
                entity_type: None,
                entity_id: None,
                field: None,
                message: d_msg.clone(),
            });
        }

        if let Some(ref mut model) = mat_report.model {
            let effective_batch = mat_report
                .review_application
                .as_ref()
                .map(|app| &app.resolved_batch)
                .unwrap_or(&batch);

            let mut effective_review = review_opt.clone();
            if let Some(ref mut rev) = effective_review {
                if rev.decision.grants_approval()
                    && mat_report.status == MaterializationStatus::MaterializedValid
                {
                    model.authority_status = ScheduleAuthorityStatus::HumanReviewed;
                    if let Ok(final_sha) = model.canonical_sha256() {
                        model.revision.model_sha256 = Some(final_sha);
                    }
                }
            }

            let model_sha_now = model.canonical_sha256().ok();
            materialized_model_sha = model_sha_now.clone();
            materialized_revision = Some(model.revision.schedule_revision);

            let elig = check_schedule_export_eligibility(
                model,
                Some(effective_batch),
                effective_review.as_ref(),
                &ext_limits,
            );
            eligibility_opt = Some(elig);
            provenance_summary = Some(build_provenance_summary(
                model,
                model_sha_now,
                None,
                None,
                Some(params.pdf_file.clone()),
                Some(rust_pdf_sha256.clone()),
                "PDF schedule extraction draft materialized without running external CPM.",
            ));

            if mat_report.status == MaterializationStatus::MaterializedValid {
                if let Some((ref rel_model, ref model_out_path)) = resolved_model_out {
                    let model_json = serde_json::to_vec_pretty(model).map_err(|e| {
                        SchedulingToolError::new(
                            SchedulingErrorKind::InternalServerError,
                            "MODEL_SERIALIZATION_FAILED",
                            e.to_string(),
                        )
                    })?;
                    write_file_atomically(model_out_path, &model_json).map_err(|e| {
                        SchedulingToolError::new(
                            SchedulingErrorKind::ExportWriteFailure,
                            "MODEL_FILE_WRITE_FAILED",
                            format!(
                                "Failed to write materialized ScheduleModel to '{}': {e}",
                                model_out_path.display()
                            ),
                        )
                    })?;
                    model_written_rel = Some(rel_model.clone());
                }
            }
        }

        materialization_opt = Some(mat_report);
    }

    let page_count = py_res
        .result
        .get("page_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(first_doc.page_count.unwrap_or(1) as u64) as u32;
    let tables_inspected = py_res
        .result
        .get("tables_inspected")
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as u32;

    let (success, outcome) = if let Some(ref mat) = materialization_opt {
        if mat.status == MaterializationStatus::MaterializedValid {
            if diagnostics.is_empty() {
                (true, SchedulingOutcomeKind::Succeeded)
            } else {
                (true, SchedulingOutcomeKind::SucceededWithWarnings)
            }
        } else {
            (false, SchedulingOutcomeKind::Blocked)
        }
    } else if val_report.is_ready_for_materialization {
        (true, SchedulingOutcomeKind::Succeeded)
    } else {
        (true, SchedulingOutcomeKind::SucceededWithWarnings)
    };

    let data = ExtractPdfScheduleData {
        pdf_file: params.pdf_file.clone(),
        verified_pdf_sha256: rust_pdf_sha256,
        page_count,
        tables_inspected,
        activity_candidate_count: batch.activities.len(),
        dependency_candidate_count: batch.dependencies.len(),
        wbs_candidate_count: batch.wbs_elements.len(),
        extraction_batch_sha256: batch_sha256,
        output_batch_file: resolved_batch_out.map(|(rel, _)| rel),
        output_schedule_model_file: model_written_rel,
        extraction_batch: batch,
        extraction_validation: val_report,
        materialization: materialization_opt,
        export_eligibility: eligibility_opt,
    };

    Ok(SchedulingToolResponse {
        schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
        success,
        operation: "cemp_schedule_pdf_extract".to_string(),
        outcome,
        error_kind: None,
        error_code: None,
        error_message: None,
        result: Some(data),
        diagnostics,
        provenance: provenance_summary,
        model_sha256: materialized_model_sha,
        revision: materialized_revision,
        warnings: Vec::new(),
    })
}

/// Top-level async MCP handler for `cemp_schedule_pdf_extract`.
pub async fn execute_extract_pdf_schedule(
    workspace: &Path,
    python_manager: &PythonWorkerManager,
    params: ExtractPdfScheduleParams,
) -> Result<CallToolResult, McpError> {
    let limits = params.limits.clone().unwrap_or_default();
    let outcome = handle_extract_pdf_schedule(workspace, python_manager, &params).await;
    encode_tool_outcome(
        "cemp_schedule_pdf_extract",
        outcome,
        limits.max_output_bytes,
    )
}
