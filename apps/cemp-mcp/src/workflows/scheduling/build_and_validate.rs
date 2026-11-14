//! MCP handlers for `build_and_calculate_schedule` and `validate_schedule_model`.

use super::{
    build_provenance_summary, calc_diags_to_scheduling, enforce_request_bounds, map_cpm_error,
    map_validation_error, resolve_schedule_model_input, validation_issues_to_diagnostics,
    SchedulingDiagnostic, SchedulingErrorKind, SchedulingMcpLimits, SchedulingOutcomeKind,
    SchedulingToolError, SchedulingToolResponse, SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION,
};
use cemp_primavera::{PrimaveraExportCapabilities, PrimaveraExportFormat};
use cemp_schedule::{
    check_schedule_export_eligibility, ActivityId, BaseCurrencyConsolidation, CashFlowResult,
    CostCalculationOutput, CostCalculationProvenance, CostCalculationResult, CostEngine,
    CostEngineConfig, CostEngineError, CpmCalculationMetadata, CpmConfig, CriticalPathSummary,
    CurrencyCode, CurrencySliceSummary, ExportEligibilityReport, ExtractionBatch, ExtractionLimits,
    HumanReviewRecord, PhaseCostTotals, ScheduleAuthorityStatus, ScheduleCalculationOutput,
    ScheduleCalculationResult, ScheduleEngine, ScheduleModel, ScheduleTickInstant, SignedDuration,
    TimestampUtc, ValidationReport,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const fn default_true() -> bool {
    true
}

/// Optional CPM configuration exposed cleanly with safe JSON Schema fields.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildCpmOptions {
    /// Total float threshold at or below which an activity is treated as critical (`<= 0` by default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critical_float_threshold_seconds: Option<i64>,
    /// Maximum critical paths enumerated before truncation flag is raised (defaults to engine default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_critical_paths: Option<usize>,
    /// Optional explicit calculation timestamp preserved into CPM metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculation_timestamp: Option<TimestampUtc>,
}

/// Input parameters for `build_and_calculate_schedule`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildAndCalculateScheduleParams {
    /// Inline canonical [`ScheduleModel`] JSON payload (mutually exclusive with `schedule_model_file`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_model: Option<ScheduleModel>,
    /// Workspace-relative path to a canonical [`ScheduleModel`] JSON file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_model_file: Option<String>,
    /// Run strict domain validation prior to calculation (default `true`).
    #[serde(default = "default_true")]
    pub strict_validation: bool,
    /// Run M7.2 deterministic CPM scheduling engine (default `true`).
    #[serde(default = "default_true")]
    pub compute_cpm: bool,
    /// Run M7.3 deterministic budget, resource cost, and cash-flow engine (default `true`).
    #[serde(default = "default_true")]
    pub compute_cost: bool,
    /// Optional M7.2 CPM settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpm_config: Option<BuildCpmOptions>,
    /// Optional M7.3 cost/FX/cash-flow settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_config: Option<CostEngineConfig>,
    /// Include per-activity CPM date/float summaries bounded by `limits.max_detail_items` (default `true`).
    #[serde(default = "default_true")]
    pub include_activity_details: bool,
    /// Include M7.3 time-phased cash-flow buckets and S-curve summary (default `true`).
    #[serde(default = "default_true")]
    pub include_cash_flow: bool,
    /// Include full raw `ScheduleCalculationResult` payload (default `false`).
    #[serde(default)]
    pub include_full_cpm_result: bool,
    /// Include full raw `CostCalculationResult` payload (default `false`).
    #[serde(default)]
    pub include_full_cost_result: bool,
    /// Optional security/resource bounds override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SchedulingMcpLimits>,
}

/// Per-activity CPM summary entry surfaced in `build_and_calculate_schedule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivityCpmSummary {
    pub activity_id: ActivityId,
    pub activity_code: String,
    pub name: String,
    pub early_start_ticks: i64,
    pub early_finish_ticks: i64,
    pub late_start_ticks: i64,
    pub late_finish_ticks: i64,
    pub total_float_ticks: i64,
    pub free_float_ticks: i64,
    pub is_critical: bool,
}

/// Concise CPM output summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CpmSummaryView {
    pub canonical_result_sha256: String,
    pub calculated_project_start: ScheduleTickInstant,
    pub calculated_project_finish: ScheduleTickInstant,
    pub total_project_duration_ticks: i64,
    pub activity_count: usize,
    pub critical_activity_ids: Vec<ActivityId>,
    pub critical_paths: Vec<CriticalPathSummary>,
    pub critical_paths_truncated: bool,
    pub activity_details_truncated: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_summaries: Vec<ActivityCpmSummary>,
    pub metadata: CpmCalculationMetadata,
}

/// Concise M7.3 cost & cash-flow summary preserving Unknown vs Zero semantics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostSummaryView {
    pub canonical_cost_result_sha256: String,
    pub provenance: CostCalculationProvenance,
    pub project_totals: PhaseCostTotals,
    pub by_currency: BTreeMap<CurrencyCode, CurrencySliceSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_currency_consolidation: Option<BaseCurrencyConsolidation>,
    pub reconciliation_matches_wbs: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cash_flow: Option<CashFlowResult>,
}

/// Structured output returned by `build_and_calculate_schedule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildAndCalculateScheduleData {
    pub project_id: String,
    pub project_name: String,
    pub validation: ValidationReport,
    pub effective_authority_status: ScheduleAuthorityStatus,
    pub engineering_checked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpm_summary: Option<CpmSummaryView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummaryView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_cpm_result: Option<ScheduleCalculationResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_cost_result: Option<CostCalculationResult>,
}

/// Input parameters for `validate_schedule_model`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ValidateScheduleModelParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_model: Option<ScheduleModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_model_file: Option<String>,
    /// Enforce strict domain validation failure semantics (default `true`).
    #[serde(default = "default_true")]
    pub strict: bool,
    /// Optionally verify M7.2 CPM executability without mutating the model (default `false`).
    #[serde(default)]
    pub check_cpm_feasibility: bool,
    /// Optionally verify M7.3 cost/cash-flow executability (default `false`).
    #[serde(default)]
    pub check_cost_feasibility: bool,
    /// Optional M7.4 extraction batch to verify review/provenance eligibility separately.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_batch: Option<ExtractionBatch>,
    /// Optional M7.4 human review record to verify export approval separately.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_review: Option<HumanReviewRecord>,
    /// Optional Primavera version profile to inspect offline compatibility restrictions (e.g. `P6R22_12`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_primavera_version: Option<String>,
    /// Optional Primavera export format (`xer` or `pmxml`, defaults to `xer` when version given).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_primavera_format: Option<PrimaveraExportFormat>,
    /// Optional security/resource bounds override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SchedulingMcpLimits>,
}

/// Structured governance separation returned by `validate_schedule_model`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ValidationAuthorityMatrix {
    pub structural_schema_valid: bool,
    pub strict_validation_passed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpm_feasible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_feasible: Option<bool>,
    pub human_review_approved: bool,
    pub export_eligible: bool,
    /// Always `false` offline: genuine Primavera P6 import readiness requires M7.8 host verification.
    pub primavera_import_ready: bool,
    /// Always `false` for schedule domain checks: schedule validity never grants structural EngineeringChecked.
    pub engineering_checked: bool,
}

/// Structured output returned by `validate_schedule_model`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ValidateScheduleModelData {
    pub project_id: String,
    pub authority_matrix: ValidationAuthorityMatrix,
    pub validation_report: ValidationReport,
    pub export_eligibility: ExportEligibilityReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpm_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primavera_capabilities: Option<PrimaveraExportCapabilities>,
}

pub fn handle_build_and_calculate_schedule(
    workspace: &Path,
    params: &BuildAndCalculateScheduleParams,
) -> Result<SchedulingToolResponse<BuildAndCalculateScheduleData>, SchedulingToolError> {
    let limits = params.limits.clone().unwrap_or_default();
    enforce_request_bounds(params, &limits)?;

    let (model, source_file_opt) = resolve_schedule_model_input(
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
    let validation = model.validate();
    let provenance_base = build_provenance_summary(
        &model,
        Some(model_sha256.clone()),
        None,
        None,
        source_file_opt.as_ref().map(|(rel, _)| rel.clone()),
        None,
        "In-memory deterministic M7.2/M7.3 calculation; does not modify source files or grant EngineeringChecked.",
    );

    if params.strict_validation {
        if let Err(err) = model.validate_strict() {
            let tool_err = map_validation_error(err).with_provenance(
                Some(provenance_base),
                Some(model_sha256),
                Some(model.revision.schedule_revision),
            );
            return Err(tool_err);
        }
    }

    let cpm_cfg = build_cpm_config(params.cpm_config.as_ref(), params.cost_config.as_ref());
    let mut diagnostics = validation_issues_to_diagnostics(&validation);
    let mut warnings = Vec::new();
    for issue in &validation.issues {
        if issue.severity == cemp_schedule::ValidationSeverity::Warning {
            warnings.push(format!("[{}] {}", issue.code, issue.message));
        }
    }

    let cpm_out: Option<ScheduleCalculationOutput> = if params.compute_cpm || params.compute_cost {
        let out = ScheduleEngine::calculate_with_config(&model, &cpm_cfg).map_err(|e| {
            map_cpm_error(e).with_provenance(
                Some(provenance_base.clone()),
                Some(model_sha256.clone()),
                Some(model.revision.schedule_revision),
            )
        })?;
        diagnostics.extend(calc_diags_to_scheduling(&out.diagnostics));
        warnings.extend(out.result.metadata.warnings.clone());
        Some(out)
    } else {
        None
    };

    let cost_out: Option<CostCalculationOutput> = if params.compute_cost {
        let mut cost_cfg = params.cost_config.clone().unwrap_or_default();
        cost_cfg.cpm = cpm_cfg.clone();
        let cpm_ref = cpm_out
            .as_ref()
            .ok_or_else(|| {
                SchedulingToolError::new(
                    SchedulingErrorKind::InternalServerError,
                    "MISSING_INTERNAL_CPM",
                    "Internal invariant violated: CPM output missing before cost calculation",
                )
            })?
            .result
            .clone();
        let out = CostEngine::calculate_with_cpm(&model, &cpm_ref, &cost_cfg).map_err(|e| {
            map_cost_error(e).with_provenance(
                Some(provenance_base.clone()),
                Some(model_sha256.clone()),
                Some(model.revision.schedule_revision),
            )
        })?;
        diagnostics.extend(calc_diags_to_scheduling(&out.result.diagnostics));
        warnings.extend(out.result.warnings.clone());
        Some(out)
    } else {
        None
    };

    let cpm_summary = if params.compute_cpm {
        cpm_out.as_ref().map(|out| {
            summarize_cpm_output(
                &model,
                out,
                params.include_activity_details,
                limits.max_detail_items,
            )
        })
    } else {
        None
    };

    let cost_summary = cost_out
        .as_ref()
        .map(|out| summarize_cost_output(out, params.include_cash_flow));

    let effective_authority_status = if model.authority_status == ScheduleAuthorityStatus::Draft
        && (cpm_out.is_some() || cost_out.is_some())
    {
        ScheduleAuthorityStatus::CalculationVerified
    } else {
        model.authority_status
    };

    let mut provenance = provenance_base;
    provenance.authority_status = Some(effective_authority_status);
    provenance.cpm_result_sha256 = cpm_out.as_ref().map(|c| c.canonical_result_sha256.clone());
    provenance.cost_result_sha256 = cost_out
        .as_ref()
        .map(|c| c.canonical_cost_result_sha256.clone());

    let outcome = if warnings.is_empty()
        && !diagnostics
            .iter()
            .any(|d| d.severity == "warning" || d.severity == "error")
    {
        SchedulingOutcomeKind::Succeeded
    } else {
        SchedulingOutcomeKind::SucceededWithWarnings
    };

    Ok(SchedulingToolResponse {
        schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
        success: true,
        operation: "build_and_calculate_schedule".to_string(),
        outcome,
        error_kind: None,
        error_code: None,
        error_message: None,
        result: Some(BuildAndCalculateScheduleData {
            project_id: model.project.project_id.as_str().to_string(),
            project_name: model.project.name.clone(),
            validation,
            effective_authority_status,
            engineering_checked: false,
            cpm_summary,
            cost_summary,
            full_cpm_result: if params.include_full_cpm_result {
                cpm_out.map(|o| o.result)
            } else {
                None
            },
            full_cost_result: if params.include_full_cost_result {
                cost_out.map(|o| o.result)
            } else {
                None
            },
        }),
        diagnostics,
        provenance: Some(provenance),
        model_sha256: Some(model_sha256),
        revision: Some(model.revision.schedule_revision),
        warnings,
    })
}

pub fn handle_validate_schedule_model(
    workspace: &Path,
    params: &ValidateScheduleModelParams,
) -> Result<SchedulingToolResponse<ValidateScheduleModelData>, SchedulingToolError> {
    let limits = params.limits.clone().unwrap_or_default();
    enforce_request_bounds(params, &limits)?;

    let (model, source_file_opt) = resolve_schedule_model_input(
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

    let validation_report = model.validate();
    let strict_ok = model.validate_strict().is_ok();
    let mut diagnostics = validation_issues_to_diagnostics(&validation_report);
    let mut warnings: Vec<String> = validation_report
        .issues
        .iter()
        .filter(|i| i.severity == cemp_schedule::ValidationSeverity::Warning)
        .map(|i| format!("[{}] {}", i.code, i.message))
        .collect();

    let (cpm_feasible, cpm_error) = if params.check_cpm_feasibility {
        match ScheduleEngine::calculate(&model) {
            Ok(_) => (Some(true), None),
            Err(err) => {
                diagnostics.push(SchedulingDiagnostic {
                    severity: "error".to_string(),
                    code: "CPM_FEASIBILITY_FAILED".to_string(),
                    entity_type: None,
                    entity_id: None,
                    field: None,
                    message: err.to_string(),
                });
                (Some(false), Some(err.to_string()))
            }
        }
    } else {
        (None, None)
    };

    let (cost_feasible, cost_error) = if params.check_cost_feasibility {
        match CostEngine::calculate(&model) {
            Ok(_) => (Some(true), None),
            Err(err) => {
                diagnostics.push(SchedulingDiagnostic {
                    severity: "error".to_string(),
                    code: "COST_FEASIBILITY_FAILED".to_string(),
                    entity_type: None,
                    entity_id: None,
                    field: None,
                    message: err.to_string(),
                });
                (Some(false), Some(err.to_string()))
            }
        }
    } else {
        (None, None)
    };

    let extraction_limits = ExtractionLimits::default();
    let export_eligibility = check_schedule_export_eligibility(
        &model,
        params.extraction_batch.as_ref(),
        params.human_review.as_ref(),
        &extraction_limits,
    );

    let primavera_capabilities = match (
        params.target_primavera_version.as_deref(),
        params.target_primavera_format,
    ) {
        (None, None) => None,
        (ver_opt, fmt_opt) => {
            let ver_str = ver_opt.unwrap_or("22.12");
            let parsed_ver = super::primavera::parse_mcp_primavera_version(ver_str)?;
            let format = fmt_opt.unwrap_or(PrimaveraExportFormat::Xer);
            let caps = PrimaveraExportCapabilities::for_version(format, parsed_ver);
            for note in &caps.compatibility_restrictions {
                warnings.push(format!("[PRIMAVERA_COMPATIBILITY] {note}"));
            }
            Some(caps)
        }
    };

    let authority_matrix = ValidationAuthorityMatrix {
        structural_schema_valid: validation_report.is_valid,
        strict_validation_passed: strict_ok,
        cpm_feasible,
        cost_feasible,
        human_review_approved: export_eligibility.is_eligible && params.human_review.is_some(),
        export_eligible: export_eligibility.is_eligible,
        primavera_import_ready: false,
        engineering_checked: false,
    };

    let provenance = build_provenance_summary(
        &model,
        Some(model_sha256.clone()),
        None,
        None,
        source_file_opt.map(|(p, _)| p),
        None,
        "Read-only schedule validation separates schema/CPM/cost checks from M7.4 human approval, M7.8 live P6 ImportReady, and structural EngineeringChecked.",
    );

    let data = ValidateScheduleModelData {
        project_id: model.project.project_id.as_str().to_string(),
        authority_matrix,
        validation_report: validation_report.clone(),
        export_eligibility,
        cpm_error: cpm_error.clone(),
        cost_error: cost_error.clone(),
        primavera_capabilities,
    };

    if params.strict
        && (!validation_report.is_valid
            || cpm_feasible == Some(false)
            || cost_feasible == Some(false))
    {
        let mut msg = format!(
            "Schedule model validation failed ({} structural error(s))",
            validation_report.error_count
        );
        if let Some(ref e) = cpm_error {
            msg.push_str(&format!("; CPM error: {e}"));
        }
        if let Some(ref e) = cost_error {
            msg.push_str(&format!("; Cost error: {e}"));
        }
        let kind = if !validation_report.is_valid {
            SchedulingErrorKind::InvalidSchedule
        } else if cpm_feasible == Some(false) {
            SchedulingErrorKind::CpmCalculationFailure
        } else {
            SchedulingErrorKind::CostCalculationFailure
        };
        return Err(
            SchedulingToolError::new(kind, "SCHEDULE_VALIDATION_FAILED", msg)
                .with_diagnostics(diagnostics)
                .with_provenance(
                    Some(provenance),
                    Some(model_sha256),
                    Some(model.revision.schedule_revision),
                )
                .with_partial_result(&data),
        );
    }

    let outcome = if validation_report.is_valid
        && warnings.is_empty()
        && cpm_feasible != Some(false)
        && cost_feasible != Some(false)
    {
        SchedulingOutcomeKind::Validated
    } else if validation_report.is_valid {
        SchedulingOutcomeKind::SucceededWithWarnings
    } else {
        SchedulingOutcomeKind::InvalidInput
    };

    Ok(SchedulingToolResponse {
        schema_version: SCHEDULING_MCP_ENVELOPE_SCHEMA_VERSION.to_string(),
        success: true,
        operation: "validate_schedule_model".to_string(),
        outcome,
        error_kind: None,
        error_code: None,
        error_message: None,
        result: Some(data),
        diagnostics,
        provenance: Some(provenance),
        model_sha256: Some(model_sha256),
        revision: Some(model.revision.schedule_revision),
        warnings,
    })
}

fn build_cpm_config(
    cpm_opt: Option<&BuildCpmOptions>,
    cost_opt: Option<&CostEngineConfig>,
) -> CpmConfig {
    let mut cfg = CpmConfig::default();
    if let Some(opts) = cpm_opt {
        if let Some(thresh) = opts.critical_float_threshold_seconds {
            cfg.critical_float_threshold = SignedDuration::from_seconds(thresh);
        }
        if let Some(max_paths) = opts.max_critical_paths {
            cfg.max_critical_paths = max_paths;
        }
        if let Some(ts) = opts.calculation_timestamp {
            cfg.calculation_timestamp = Some(ts);
        }
    } else if let Some(cost_cfg) = cost_opt {
        cfg.calculation_timestamp = cost_cfg.calculated_at;
    }
    cfg
}

pub fn summarize_cpm_output(
    model: &ScheduleModel,
    out: &ScheduleCalculationOutput,
    include_activity_details: bool,
    max_detail_items: usize,
) -> CpmSummaryView {
    let total_duration = out
        .result
        .metadata
        .calculated_project_finish
        .ticks()
        .saturating_sub(out.result.metadata.calculated_project_start.ticks());

    let mut activity_summaries = Vec::new();
    let mut activity_details_truncated = false;

    if include_activity_details {
        let activity_lookup: BTreeMap<&ActivityId, (&str, &str)> = model
            .activities
            .iter()
            .map(|a| (&a.activity_id, (a.activity_code.as_str(), a.name.as_str())))
            .collect();

        for (idx, (act_id, res)) in out.result.activity_results.iter().enumerate() {
            if idx >= max_detail_items {
                activity_details_truncated = true;
                break;
            }
            let (code, name) = activity_lookup.get(act_id).copied().unwrap_or(("", ""));
            activity_summaries.push(ActivityCpmSummary {
                activity_id: act_id.clone(),
                activity_code: code.to_string(),
                name: name.to_string(),
                early_start_ticks: res.early_start.ticks(),
                early_finish_ticks: res.early_finish.ticks(),
                late_start_ticks: res.late_start.ticks(),
                late_finish_ticks: res.late_finish.ticks(),
                total_float_ticks: res.total_float.ticks(),
                free_float_ticks: res.free_float.ticks(),
                is_critical: res.is_critical,
            });
        }
    }

    CpmSummaryView {
        canonical_result_sha256: out.canonical_result_sha256.clone(),
        calculated_project_start: out.result.metadata.calculated_project_start,
        calculated_project_finish: out.result.metadata.calculated_project_finish,
        total_project_duration_ticks: total_duration,
        activity_count: out.result.activity_results.len(),
        critical_activity_ids: out.critical_activity_ids.iter().cloned().collect(),
        critical_paths: out.result.critical_paths.clone(),
        critical_paths_truncated: out.critical_paths_truncated,
        activity_details_truncated,
        activity_summaries,
        metadata: out.result.metadata.clone(),
    }
}

pub fn summarize_cost_output(
    out: &CostCalculationOutput,
    include_cash_flow: bool,
) -> CostSummaryView {
    CostSummaryView {
        canonical_cost_result_sha256: out.canonical_cost_result_sha256.clone(),
        provenance: out.result.provenance.clone(),
        project_totals: out.result.aggregation.project_totals.clone(),
        by_currency: out.result.aggregation.by_currency.clone(),
        base_currency_consolidation: out.result.aggregation.base_currency_consolidation.clone(),
        reconciliation_matches_wbs: out
            .result
            .aggregation
            .reconciliation
            .project_matches_wbs_rollup,
        cash_flow: if include_cash_flow {
            Some(out.result.cash_flow.clone())
        } else {
            None
        },
    }
}

pub fn map_cost_error(err: CostEngineError) -> SchedulingToolError {
    match err {
        CostEngineError::Validation(val) => map_validation_error(val),
        CostEngineError::Schedule(sched) => map_cpm_error(sched),
        other => SchedulingToolError::new(
            SchedulingErrorKind::CostCalculationFailure,
            "COST_CALCULATION_FAILED",
            other.to_string(),
        ),
    }
}
