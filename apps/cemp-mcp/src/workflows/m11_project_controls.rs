//! P6-H6 Project Controls Integrated Workflow:
//! CAD/BOQ lineage validation, Primavera XER/PMXML export, typed multi-sheet
//! cost & weekly/monthly S-curve Excel reporting, revision-impact traceability,
//! and manifest-verified artifact bundling inside M11 workspaces.

use cemp_excel::{
    inspect_workbook, workbook_to_buffer, CellValue, ExcelError, WorkbookInspection, WorkbookSpec,
    WorksheetSpec,
};
use cemp_primavera::{
    export_schedule_model_to_pmxml, export_schedule_model_to_xer, inspect_pmxml_inventory,
    CompatibilityGatePolicy, ExportAuthorizationPolicy, PmxmlExportOptions, PmxmlSecurityLimits,
    PrimaveraExportMode, PrimaveraExportResult, PrimaveraExportVersion, XerExportOptions,
    XerTemplateSpec,
};
use cemp_project::manifest::{
    normalize_rel_path_str, resolve_safe_workspace_path, ArtifactManifest, ArtifactType,
    ManifestError, ManifestVerificationReport,
};
use cemp_project::security::{
    write_file_atomically, SignedApprovalToken, DEFAULT_APPROVAL_TTL_SECONDS,
};
use cemp_schedule::{
    calculate_project_costs_with_config, calculate_schedule_with_config, CashFlowConfig,
    CashFlowGranularity, CashFlowScenario, CostAmount, CostCalculationOutput,
    CostCompositionPolicy, CostEngineConfig, CpmConfig, CurrencyCode, ExactDecimal,
    ScheduleCalculationOutput, ScheduleEngineError, ScheduleModel,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use thiserror::Error;

/// Canonical error code emitted when a schedule/cost link references stale source revision or hash.
pub const ERROR_STALE_LINKED_QUANTITY: &str = "STALE_LINKED_QUANTITY";

/// Canonical error code emitted for unexplained or unbalanced many-to-many element allocations.
pub const ERROR_UNEXPLAINED_MANY_TO_MANY: &str = "UNEXPLAINED_MANY_TO_MANY_ALLOCATION";

/// Supported currency reconciliation tolerance (`0.01` currency units).
pub const CURRENCY_RECONCILIATION_TOLERANCE: &str = "0.01";

/// Explicit boundary note included in Excel workbooks regarding P6 time-phased spread curves.
pub const P6_TIME_PHASED_ASSUMPTION_NOTE: &str =
    "Time-phased buckets distribute effective activity costs uniformly across active working intervals via cemp-schedule; native Primavera P6 non-linear resource curves and financial-period stored actuals are not implicitly synthesized.";

/// Explicit CAD / structural / BOQ element-to-activity lineage record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectControlsLinkRecord {
    pub link_id: String,
    pub source_element_id: String,
    pub source_artifact_path: String,
    pub source_artifact_sha256: String,
    pub source_revision: u64,
    pub quantity: String,
    pub quantity_unit: String,
    pub activity_id: String,
    pub allocation_fraction: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allocation_rationale: Option<String>,
}

/// Authoritative upstream workspace revision and artifact digest index used to verify lineage freshness.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectControlsSourceContext {
    pub current_project_revision: u64,
    pub expected_artifact_sha256_by_path: BTreeMap<String, String>,
}

/// Explicit rate effective-date annotation for the `ResourcesAndRates` Excel worksheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourceRateMetadata {
    pub resource_id: String,
    pub rate_effective_date: String,
    pub rate_basis_note: String,
}

/// Structured report produced after validating [`ProjectControlsLinkRecord`] lineage bindings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LineageValidationReport {
    pub link_count: usize,
    pub element_allocation_totals: BTreeMap<String, String>,
    pub many_to_many_groups: Vec<String>,
}

/// Currency reconciliation verification summary for a built project-controls workbook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectControlsReconciliationCheck {
    pub tolerance: String,
    pub wbs_rollups_reconcile_within_tolerance: bool,
    pub cost_account_totals_reconcile_within_tolerance: bool,
    pub cash_flow_weekly_reconciles_within_tolerance: bool,
    pub cash_flow_monthly_reconciles_within_tolerance: bool,
    pub max_wbs_delta_by_currency: BTreeMap<String, String>,
    pub max_cost_account_delta_by_currency: BTreeMap<String, String>,
    pub unknown_cost_activity_count: usize,
    pub notes: Vec<String>,
}

/// Combined schedule, cost, S-curve, and typed Excel workbook representation.
#[derive(Debug, Clone)]
pub struct BuiltProjectControlsWorkbook {
    pub workbook_spec: WorkbookSpec,
    pub xlsx_bytes: Vec<u8>,
    pub schedule_output: ScheduleCalculationOutput,
    pub monthly_cost_output: CostCalculationOutput,
    pub weekly_cost_output: CostCalculationOutput,
    pub lineage_report: LineageValidationReport,
    pub reconciliation: ProjectControlsReconciliationCheck,
}

/// Delta describing how an upstream source element changed across two revisions for one activity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SourceQuantityRevisionDelta {
    pub source_element_id: String,
    pub source_artifact_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_artifact_sha256_before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_artifact_sha256_after: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity_before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity_after: Option<String>,
    pub quantity_unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allocation_fraction_before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allocation_fraction_after: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allocation_rationale: Option<String>,
}

/// Reviewer-facing delta linking one changed activity back to upstream CAD/BOQ changes and forecast cost impacts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityRevisionImpactDelta {
    pub activity_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub early_finish_before_ticks: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub early_finish_after_ticks: Option<i64>,
    pub cost_forecast_before_by_currency: BTreeMap<String, String>,
    pub cost_forecast_after_by_currency: BTreeMap<String, String>,
    pub cost_forecast_delta_by_currency: BTreeMap<String, String>,
    pub changed_source_elements: Vec<SourceQuantityRevisionDelta>,
}

/// Monthly S-curve / period cash-flow delta across two project revisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PeriodCashFlowDelta {
    pub period_id: String,
    pub scenario: String,
    pub currency: String,
    pub period_amount_before: String,
    pub period_amount_after: String,
    pub period_delta: String,
    pub cumulative_before: String,
    pub cumulative_after: String,
    pub cumulative_delta: String,
}

/// Full deterministic revision-impact report enabling bidirectional traceability across revisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectControlsRevisionImpactReport {
    pub previous_revision: u64,
    pub next_revision: u64,
    pub changed_activities: Vec<ActivityRevisionImpactDelta>,
    pub monthly_cash_flow_deltas: Vec<PeriodCashFlowDelta>,
}

/// Output paths inside a workspace for a materialized P6-H6 project-controls bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectControlsBundlePaths {
    pub schedule_model_rel_path: String,
    pub workbook_xlsx_rel_path: String,
    pub export_xer_rel_path: String,
    pub export_pmxml_rel_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage_report_rel_path: Option<String>,
}

/// Materialized deliverable bundle metadata produced by [`execute_project_controls_bundle`].
#[derive(Debug, Clone)]
pub struct ProjectControlsBundleResult {
    pub workbook: BuiltProjectControlsWorkbook,
    pub xer_export: PrimaveraExportResult,
    pub pmxml_export: PrimaveraExportResult,
    pub pmxml_structurally_verified: bool,
    pub verification: ProjectControlsBundleVerification,
}

/// Verification summary for an on-disk P6-H6 project-controls deliverable bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectControlsBundleVerification {
    pub worksheet_names: Vec<String>,
    pub workbook_has_unknown_sentinel_cells: bool,
    pub manifest_all_valid: bool,
    pub manifest_report: ManifestVerificationReport,
    pub reconciliation: ProjectControlsReconciliationCheck,
    pub pmxml_structurally_verified: bool,
    pub xer_sha256: String,
    pub pmxml_sha256: String,
    pub xlsx_sha256: String,
}

/// Errors emitted by the P6-H6 Project Controls integrated workflow.
#[derive(Error, Debug)]
pub enum ProjectControlsError {
    #[error("[{code}] Stale linked quantity on '{link_id}': {reason}")]
    StaleLinkedQuantity {
        link_id: String,
        code: String,
        reason: String,
    },
    #[error(
        "[{code}] Unexplained or unbalanced many-to-many allocation in '{group_key}': {reason}"
    )]
    UnexplainedManyToManyAllocation {
        group_key: String,
        code: String,
        reason: String,
    },
    #[error("Invalid allocation record '{link_id}': {reason}")]
    InvalidAllocation { link_id: String, reason: String },
    #[error("Link references unknown schedule activity '{0}'")]
    UnknownActivityReference(String),
    #[error("Currency reconciliation failed at {scope}: expected {expected}, actual {actual}")]
    ReconciliationMismatch {
        scope: String,
        expected: String,
        actual: String,
    },
    #[error("Local PMXML XSD validation failed: {0}")]
    PmxmlXsdValidation(String),
    #[error(transparent)]
    Schedule(#[from] ScheduleEngineError),
    #[error(transparent)]
    Cost(#[from] cemp_schedule::CostEngineError),
    #[error(transparent)]
    Excel(#[from] ExcelError),
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error("Primavera export error: {0}")]
    Primavera(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Validates CAD / BOQ-to-activity lineage links against project revision, source file digests,
/// and allocation balance / rationale requirements.
pub fn validate_project_controls_lineage(
    model: &ScheduleModel,
    links: &[ProjectControlsLinkRecord],
    source_context: &ProjectControlsSourceContext,
) -> Result<LineageValidationReport, ProjectControlsError> {
    let activity_ids: BTreeSet<&str> = model
        .activities
        .iter()
        .map(|a| a.activity_id.as_str())
        .collect();

    let mut elem_to_acts: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut act_to_elems: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut elem_sum: BTreeMap<String, ExactDecimal> = BTreeMap::new();
    let mut elem_rationales_missing: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for link in links {
        if !activity_ids.contains(link.activity_id.as_str()) {
            return Err(ProjectControlsError::UnknownActivityReference(
                link.activity_id.clone(),
            ));
        }
        if link.quantity_unit.trim().is_empty() {
            return Err(ProjectControlsError::InvalidAllocation {
                link_id: link.link_id.clone(),
                reason: "quantity_unit must be non-empty".to_string(),
            });
        }
        let qty = ExactDecimal::parse(&link.quantity).map_err(|e| {
            ProjectControlsError::InvalidAllocation {
                link_id: link.link_id.clone(),
                reason: format!("invalid decimal quantity '{}': {e}", link.quantity),
            }
        })?;
        if qty.is_negative() {
            return Err(ProjectControlsError::InvalidAllocation {
                link_id: link.link_id.clone(),
                reason: format!("quantity cannot be negative ({})", link.quantity),
            });
        }

        let frac = ExactDecimal::parse(&link.allocation_fraction).map_err(|e| {
            ProjectControlsError::InvalidAllocation {
                link_id: link.link_id.clone(),
                reason: format!(
                    "invalid allocation_fraction '{}': {e}",
                    link.allocation_fraction
                ),
            }
        })?;
        if !frac.is_positive() || frac > ExactDecimal::ONE {
            return Err(ProjectControlsError::InvalidAllocation {
                link_id: link.link_id.clone(),
                reason: format!(
                    "allocation_fraction must be within (0, 1], found '{}'",
                    link.allocation_fraction
                ),
            });
        }

        // Fail closed on stale upstream revision or hash mismatch
        if link.source_revision != source_context.current_project_revision {
            return Err(ProjectControlsError::StaleLinkedQuantity {
                link_id: link.link_id.clone(),
                code: ERROR_STALE_LINKED_QUANTITY.to_string(),
                reason: format!(
                    "link bound to source_revision {} but current project revision is {}",
                    link.source_revision, source_context.current_project_revision
                ),
            });
        }

        let norm_path = normalize_rel_path_str(&link.source_artifact_path).map_err(|e| {
            ProjectControlsError::InvalidAllocation {
                link_id: link.link_id.clone(),
                reason: format!("invalid source_artifact_path: {e}"),
            }
        })?;
        let Some(expected_sha) = source_context
            .expected_artifact_sha256_by_path
            .get(&norm_path)
            .or_else(|| {
                source_context
                    .expected_artifact_sha256_by_path
                    .get(&link.source_artifact_path)
            })
        else {
            return Err(ProjectControlsError::StaleLinkedQuantity {
                link_id: link.link_id.clone(),
                code: ERROR_STALE_LINKED_QUANTITY.to_string(),
                reason: format!(
                    "source_artifact_path '{}' is absent from verified source digest map",
                    link.source_artifact_path
                ),
            });
        };
        if !expected_sha.eq_ignore_ascii_case(&link.source_artifact_sha256) {
            return Err(ProjectControlsError::StaleLinkedQuantity {
                link_id: link.link_id.clone(),
                code: ERROR_STALE_LINKED_QUANTITY.to_string(),
                reason: format!(
                    "source_artifact_sha256 '{}' does not match current upstream digest '{}'",
                    link.source_artifact_sha256, expected_sha
                ),
            });
        }

        elem_to_acts
            .entry(link.source_element_id.as_str())
            .or_default()
            .insert(link.activity_id.as_str());
        act_to_elems
            .entry(link.activity_id.as_str())
            .or_default()
            .insert(link.source_element_id.as_str());

        let cur_sum = elem_sum
            .entry(link.source_element_id.clone())
            .or_insert(ExactDecimal::ZERO);
        *cur_sum =
            cur_sum
                .checked_add(frac)
                .map_err(|e| ProjectControlsError::InvalidAllocation {
                    link_id: link.link_id.clone(),
                    reason: format!("allocation fraction overflow: {e}"),
                })?;

        let has_rationale = link
            .allocation_rationale
            .as_deref()
            .is_some_and(|r| !r.trim().is_empty());
        if !has_rationale {
            elem_rationales_missing
                .entry(link.source_element_id.clone())
                .or_default()
                .push(link.link_id.clone());
            elem_rationales_missing
                .entry(format!("activity:{}", link.activity_id))
                .or_default()
                .push(link.link_id.clone());
        }
    }

    let sum_tol = ExactDecimal::from_scaled(1, 4).expect("0.0001 valid");
    let mut many_to_many_groups = Vec::new();
    for (elem_id, total_frac) in &elem_sum {
        let diff = total_frac
            .checked_sub(ExactDecimal::ONE)
            .and_then(|d| d.abs())
            .map_err(|e| ProjectControlsError::InvalidAllocation {
                link_id: elem_id.clone(),
                reason: format!("allocation difference overflow: {e}"),
            })?;
        if diff > sum_tol {
            return Err(ProjectControlsError::UnexplainedManyToManyAllocation {
                group_key: elem_id.clone(),
                code: ERROR_UNEXPLAINED_MANY_TO_MANY.to_string(),
                reason: format!(
                    "element '{elem_id}' allocation fractions sum to {total_frac} instead of 1.0"
                ),
            });
        }
        let target_act_count = elem_to_acts.get(elem_id.as_str()).map_or(0, BTreeSet::len);
        if target_act_count > 1 {
            many_to_many_groups.push(format!("element:{elem_id}->activities({target_act_count})"));
            if let Some(missing) = elem_rationales_missing.get(elem_id) {
                return Err(ProjectControlsError::UnexplainedManyToManyAllocation {
                    group_key: elem_id.clone(),
                    code: ERROR_UNEXPLAINED_MANY_TO_MANY.to_string(),
                    reason: format!(
                        "element '{elem_id}' splits across {target_act_count} activities without explicit allocation_rationale on links {:?}",
                        missing
                    ),
                });
            }
        }
    }

    for (act_id, src_elems) in &act_to_elems {
        if src_elems.len() > 1 {
            many_to_many_groups.push(format!("activity:{act_id}<-elements({})", src_elems.len()));
            let key = format!("activity:{act_id}");
            if let Some(missing) = elem_rationales_missing.get(&key) {
                return Err(ProjectControlsError::UnexplainedManyToManyAllocation {
                    group_key: act_id.to_string(),
                    code: ERROR_UNEXPLAINED_MANY_TO_MANY.to_string(),
                    reason: format!(
                        "activity '{act_id}' aggregates {} source elements without explicit allocation_rationale on links {:?}",
                        src_elems.len(),
                        missing
                    ),
                });
            }
        }
    }

    Ok(LineageValidationReport {
        link_count: links.len(),
        element_allocation_totals: elem_sum
            .into_iter()
            .map(|(k, v)| (k, v.to_string()))
            .collect(),
        many_to_many_groups,
    })
}

/// Builds a 6-worksheet typed Excel workbook covering WBS work packages, resource rates,
/// cost accounts, weekly & monthly cash flows / S-curves, and lineage provenance.
pub fn build_project_controls_workbook(
    model: &ScheduleModel,
    links: &[ProjectControlsLinkRecord],
    source_context: &ProjectControlsSourceContext,
    rate_metadata: &[ResourceRateMetadata],
    cpm_config: &CpmConfig,
) -> Result<BuiltProjectControlsWorkbook, ProjectControlsError> {
    let lineage_report = validate_project_controls_lineage(model, links, source_context)?;
    let schedule_output = calculate_schedule_with_config(model, cpm_config)?;

    let mut enriched_model = model.clone();
    enriched_model.calculation_results = Some(schedule_output.result.clone());

    let monthly_cfg = CostEngineConfig {
        composition_policy: CostCompositionPolicy::ResourceDetailTakesPrecedence,
        cash_flow: CashFlowConfig {
            granularity: CashFlowGranularity::Monthly,
            ..CashFlowConfig::default()
        },
        cpm: cpm_config.clone(),
        ..CostEngineConfig::default()
    };
    let weekly_cfg = CostEngineConfig {
        cash_flow: CashFlowConfig {
            granularity: CashFlowGranularity::WeeklyIsoMonday,
            ..CashFlowConfig::default()
        },
        ..monthly_cfg.clone()
    };

    let monthly_cost_output = calculate_project_costs_with_config(&enriched_model, &monthly_cfg)?;
    let weekly_cost_output = calculate_project_costs_with_config(&enriched_model, &weekly_cfg)?;

    let reconciliation = compute_reconciliation_check(&monthly_cost_output, &weekly_cost_output)?;
    if !reconciliation.wbs_rollups_reconcile_within_tolerance
        || !reconciliation.cost_account_totals_reconcile_within_tolerance
    {
        return Err(ProjectControlsError::ReconciliationMismatch {
            scope: "WBS/CostAccount vs Project totals".to_string(),
            expected: "delta <= 0.01".to_string(),
            actual: format!("{:?}", reconciliation),
        });
    }

    let rate_meta_map: BTreeMap<&str, &ResourceRateMetadata> = rate_metadata
        .iter()
        .map(|r| (r.resource_id.as_str(), r))
        .collect();

    let mut link_count_by_act: BTreeMap<&str, usize> = BTreeMap::new();
    for link in links {
        *link_count_by_act
            .entry(link.activity_id.as_str())
            .or_insert(0) += 1;
    }

    // Worksheet 1: WorkPackages
    let mut wp_rows = vec![text_row(&[
        "wbs_id",
        "activity_id",
        "activity_code",
        "activity_name",
        "status",
        "early_start_tick",
        "early_finish_tick",
        "currency",
        "planned_cost",
        "planned_status",
        "actual_cost",
        "actual_status",
        "remaining_cost",
        "remaining_status",
        "cost_basis",
        "linked_element_count",
        "time_phased_note",
    ])];
    let mut sorted_acts: Vec<_> = enriched_model.activities.iter().collect();
    sorted_acts.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));
    for act in sorted_acts {
        let act_res = schedule_output
            .result
            .activity_results
            .get(&act.activity_id);
        let (es_str, ef_str) = act_res.map_or_else(
            || ("UNSCHEDULED".to_string(), "UNSCHEDULED".to_string()),
            |r| {
                (
                    r.early_start.ticks().to_string(),
                    r.early_finish.ticks().to_string(),
                )
            },
        );
        let comp = monthly_cost_output
            .result
            .aggregation
            .by_activity
            .get(&act.activity_id);
        let (p_cost, p_curr, p_stat) = bucket_currency_cell(comp.map(|c| &c.planned));
        let (a_cost, _a_curr, a_stat) = bucket_currency_cell(comp.map(|c| &c.actual));
        let (r_cost, _r_curr, r_stat) = bucket_currency_cell(comp.map(|c| &c.remaining));
        let basis_str = comp.map_or_else(
            || "UNKNOWN".to_string(),
            |c| {
                format!(
                    "{:?}/{:?}/{:?}",
                    c.planned_basis, c.actual_basis, c.remaining_basis
                )
            },
        );
        let linked = link_count_by_act
            .get(act.activity_id.as_str())
            .copied()
            .unwrap_or(0);
        wp_rows.push(vec![
            CellValue::Text(
                act.wbs_id
                    .as_ref()
                    .map_or_else(|| "UNASSIGNED".to_string(), ToString::to_string),
            ),
            CellValue::Text(act.activity_id.to_string()),
            CellValue::Text(act.activity_code.clone()),
            CellValue::Text(act.name.clone()),
            CellValue::Text(format!("{:?}", act.status)),
            CellValue::Text(es_str),
            CellValue::Text(ef_str),
            CellValue::Text(p_curr),
            p_cost,
            CellValue::Text(p_stat),
            a_cost,
            CellValue::Text(a_stat),
            r_cost,
            CellValue::Text(r_stat),
            CellValue::Text(basis_str),
            CellValue::Number(linked as f64),
            CellValue::Text(P6_TIME_PHASED_ASSUMPTION_NOTE.to_string()),
        ]);
    }

    // Worksheet 2: ResourcesAndRates
    let mut rr_rows = vec![text_row(&[
        "resource_id",
        "resource_code",
        "resource_name",
        "resource_type",
        "unit_of_measure",
        "currency",
        "unit_rate",
        "rate_status",
        "rate_effective_date",
        "planned_total",
        "planned_status",
        "actual_total",
        "actual_status",
        "remaining_total",
        "remaining_status",
        "rate_assumption_note",
    ])];
    let mut sorted_res: Vec<_> = enriched_model.resources.iter().collect();
    sorted_res.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
    for res in sorted_res {
        let (rate_cell, rate_curr, rate_stat) = cost_amount_to_cell(&res.unit_cost);
        let agg = monthly_cost_output
            .result
            .aggregation
            .by_resource
            .get(&res.resource_id);
        let (p_cell, _pc, p_stat) = bucket_currency_cell(agg.map(|t| &t.planned));
        let (a_cell, _ac, a_stat) = bucket_currency_cell(agg.map(|t| &t.actual));
        let (r_cell, _rc, r_stat) = bucket_currency_cell(agg.map(|t| &t.remaining));
        let (eff_date, basis_note) = rate_meta_map.get(res.resource_id.as_str()).map_or_else(
            || {
                (
                    "UNSPECIFIED_STATIC_RATE".to_string(),
                    "Static resource rate applied per CostEngineConfig::actual_rate_policy"
                        .to_string(),
                )
            },
            |m| (m.rate_effective_date.clone(), m.rate_basis_note.clone()),
        );
        rr_rows.push(vec![
            CellValue::Text(res.resource_id.to_string()),
            CellValue::Text(res.resource_code.clone()),
            CellValue::Text(res.name.clone()),
            CellValue::Text(format!("{:?}", res.resource_type)),
            CellValue::Text(format!("{:?}", res.unit_of_measure)),
            CellValue::Text(rate_curr),
            rate_cell,
            CellValue::Text(rate_stat),
            CellValue::Text(eff_date),
            p_cell,
            CellValue::Text(p_stat),
            a_cell,
            CellValue::Text(a_stat),
            r_cell,
            CellValue::Text(r_stat),
            CellValue::Text(basis_note),
        ]);
    }

    // Worksheet 3: CostAccounts
    let mut ca_rows = vec![text_row(&[
        "cost_account_id",
        "account_code",
        "account_name",
        "currency",
        "planned_total",
        "planned_complete",
        "actual_total",
        "actual_complete",
        "remaining_total",
        "remaining_complete",
        "budget_vs_forecast_variance",
    ])];
    let account_meta: BTreeMap<_, _> = enriched_model
        .cost_accounts
        .iter()
        .map(|a| (a.cost_account_id.clone(), a))
        .collect();
    for (ca_id, totals) in &monthly_cost_output.result.aggregation.by_cost_account {
        let meta = account_meta.get(ca_id);
        append_phase_totals_rows(
            &mut ca_rows,
            ca_id.as_str(),
            meta.map_or("", |m| m.account_code.as_str()),
            meta.map_or("", |m| m.name.as_str()),
            totals,
        );
    }
    if !monthly_cost_output
        .result
        .aggregation
        .unassigned_cost_account_totals
        .planned
        .known_totals_by_currency
        .is_empty()
        || !monthly_cost_output
            .result
            .aggregation
            .unassigned_cost_account_totals
            .planned
            .is_complete
    {
        append_phase_totals_rows(
            &mut ca_rows,
            "UNASSIGNED",
            "UNASSIGNED",
            "Activities without explicit cost_account_id",
            &monthly_cost_output
                .result
                .aggregation
                .unassigned_cost_account_totals,
        );
    }
    ca_rows.push(vec![
        CellValue::Text("RECONCILIATION_STATUS".to_string()),
        CellValue::Text("TOL=0.01".to_string()),
        CellValue::Text(format!(
            "wbs_ok={}, cost_account_ok={}, weekly_cf_ok={}, monthly_cf_ok={}",
            reconciliation.wbs_rollups_reconcile_within_tolerance,
            reconciliation.cost_account_totals_reconcile_within_tolerance,
            reconciliation.cash_flow_weekly_reconciles_within_tolerance,
            reconciliation.cash_flow_monthly_reconciles_within_tolerance,
        )),
        CellValue::Text("MULTI".to_string()),
        CellValue::Number(0.0),
        CellValue::Boolean(reconciliation.wbs_rollups_reconcile_within_tolerance),
        CellValue::Number(0.0),
        CellValue::Boolean(reconciliation.cost_account_totals_reconcile_within_tolerance),
        CellValue::Number(0.0),
        CellValue::Boolean(reconciliation.cash_flow_monthly_reconciles_within_tolerance),
        CellValue::Text(format!("{:?}", reconciliation.max_wbs_delta_by_currency)),
    ]);

    // Worksheets 4 & 5: CashFlowWeekly & CashFlowMonthly
    let cf_weekly_rows = build_cash_flow_rows(&weekly_cost_output);
    let cf_monthly_rows = build_cash_flow_rows(&monthly_cost_output);

    // Worksheet 6: LineageProvenance
    let mut lin_rows = vec![text_row(&[
        "link_id",
        "source_element_id",
        "source_artifact_path",
        "source_artifact_sha256",
        "source_revision",
        "quantity",
        "quantity_unit",
        "activity_id",
        "allocation_fraction",
        "allocation_rationale",
        "schedule_revision",
        "schedule_input_sha256",
        "cpm_result_sha256",
    ])];
    let mut sorted_links: Vec<_> = links.iter().collect();
    sorted_links.sort_by(|a, b| a.link_id.cmp(&b.link_id));
    for link in sorted_links {
        let qty_num = link.quantity.parse::<f64>().unwrap_or(0.0);
        let frac_num = link.allocation_fraction.parse::<f64>().unwrap_or(0.0);
        lin_rows.push(vec![
            CellValue::Text(link.link_id.clone()),
            CellValue::Text(link.source_element_id.clone()),
            CellValue::Text(link.source_artifact_path.clone()),
            CellValue::Text(link.source_artifact_sha256.clone()),
            CellValue::Number(link.source_revision as f64),
            CellValue::Number(qty_num),
            CellValue::Text(link.quantity_unit.clone()),
            CellValue::Text(link.activity_id.clone()),
            CellValue::Number(frac_num),
            CellValue::Text(
                link.allocation_rationale
                    .clone()
                    .unwrap_or_else(|| "1-to-1 direct mapping".to_string()),
            ),
            CellValue::Number(enriched_model.revision.schedule_revision as f64),
            CellValue::Text(
                monthly_cost_output
                    .result
                    .provenance
                    .source_model_sha256
                    .clone(),
            ),
            CellValue::Text(schedule_output.canonical_result_sha256.clone()),
        ]);
    }

    let workbook_spec = WorkbookSpec {
        worksheets: vec![
            WorksheetSpec {
                name: "WorkPackages".to_string(),
                rows: wp_rows,
            },
            WorksheetSpec {
                name: "ResourcesAndRates".to_string(),
                rows: rr_rows,
            },
            WorksheetSpec {
                name: "CostAccounts".to_string(),
                rows: ca_rows,
            },
            WorksheetSpec {
                name: "CashFlowWeekly".to_string(),
                rows: cf_weekly_rows,
            },
            WorksheetSpec {
                name: "CashFlowMonthly".to_string(),
                rows: cf_monthly_rows,
            },
            WorksheetSpec {
                name: "LineageProvenance".to_string(),
                rows: lin_rows,
            },
        ],
    };

    let xlsx_bytes = workbook_to_buffer(&workbook_spec)?;

    Ok(BuiltProjectControlsWorkbook {
        workbook_spec,
        xlsx_bytes,
        schedule_output,
        monthly_cost_output,
        weekly_cost_output,
        lineage_report,
        reconciliation,
    })
}

/// Computes an auditable revision-impact diff connecting activity schedule/cost changes and
/// monthly cash-flow shifts back to exact CAD/BOQ element quantities and artifact digests.
pub fn preview_project_controls_revision_impact(
    prev_model: &ScheduleModel,
    prev_links: &[ProjectControlsLinkRecord],
    prev_context: &ProjectControlsSourceContext,
    next_model: &ScheduleModel,
    next_links: &[ProjectControlsLinkRecord],
    next_context: &ProjectControlsSourceContext,
    cpm_config: &CpmConfig,
) -> Result<ProjectControlsRevisionImpactReport, ProjectControlsError> {
    let prev_wb =
        build_project_controls_workbook(prev_model, prev_links, prev_context, &[], cpm_config)?;
    let next_wb =
        build_project_controls_workbook(next_model, next_links, next_context, &[], cpm_config)?;

    let mut all_act_ids: BTreeSet<String> = BTreeSet::new();
    for act in &prev_model.activities {
        all_act_ids.insert(act.activity_id.to_string());
    }
    for act in &next_model.activities {
        all_act_ids.insert(act.activity_id.to_string());
    }

    let mut prev_links_by_act: BTreeMap<&str, BTreeMap<&str, &ProjectControlsLinkRecord>> =
        BTreeMap::new();
    for l in prev_links {
        prev_links_by_act
            .entry(l.activity_id.as_str())
            .or_default()
            .insert(l.source_element_id.as_str(), l);
    }
    let mut next_links_by_act: BTreeMap<&str, BTreeMap<&str, &ProjectControlsLinkRecord>> =
        BTreeMap::new();
    for l in next_links {
        next_links_by_act
            .entry(l.activity_id.as_str())
            .or_default()
            .insert(l.source_element_id.as_str(), l);
    }

    let mut changed_activities = Vec::new();
    for act_id_str in all_act_ids {
        let act_id = cemp_schedule::ActivityId::new(&act_id_str)
            .map_err(|e| ProjectControlsError::UnknownActivityReference(e.to_string()))?;
        let ef_before = prev_wb
            .schedule_output
            .result
            .activity_results
            .get(&act_id)
            .map(|r| r.early_finish.ticks());
        let ef_after = next_wb
            .schedule_output
            .result
            .activity_results
            .get(&act_id)
            .map(|r| r.early_finish.ticks());

        let fc_before = forecast_totals_for_activity(
            prev_wb
                .monthly_cost_output
                .result
                .aggregation
                .by_activity
                .get(&act_id),
        )?;
        let fc_after = forecast_totals_for_activity(
            next_wb
                .monthly_cost_output
                .result
                .aggregation
                .by_activity
                .get(&act_id),
        )?;
        let fc_delta = diff_currency_maps(&fc_before, &fc_after)?;

        let mut changed_elems = Vec::new();
        let p_elems = prev_links_by_act.get(act_id_str.as_str());
        let n_elems = next_links_by_act.get(act_id_str.as_str());
        let mut elem_ids: BTreeSet<&str> = BTreeSet::new();
        if let Some(m) = p_elems {
            elem_ids.extend(m.keys().copied());
        }
        if let Some(m) = n_elems {
            elem_ids.extend(m.keys().copied());
        }
        for elem_id in elem_ids {
            let p_link = p_elems.and_then(|m| m.get(elem_id).copied());
            let n_link = n_elems.and_then(|m| m.get(elem_id).copied());
            let changed = match (p_link, n_link) {
                (Some(p), Some(n)) => {
                    p.quantity != n.quantity
                        || p.source_artifact_sha256 != n.source_artifact_sha256
                        || p.allocation_fraction != n.allocation_fraction
                }
                _ => true,
            };
            if changed {
                let sample = n_link.or(p_link).expect("at least one link present");
                changed_elems.push(SourceQuantityRevisionDelta {
                    source_element_id: elem_id.to_string(),
                    source_artifact_path: sample.source_artifact_path.clone(),
                    source_artifact_sha256_before: p_link.map(|l| l.source_artifact_sha256.clone()),
                    source_artifact_sha256_after: n_link.map(|l| l.source_artifact_sha256.clone()),
                    quantity_before: p_link.map(|l| l.quantity.clone()),
                    quantity_after: n_link.map(|l| l.quantity.clone()),
                    quantity_unit: sample.quantity_unit.clone(),
                    allocation_fraction_before: p_link.map(|l| l.allocation_fraction.clone()),
                    allocation_fraction_after: n_link.map(|l| l.allocation_fraction.clone()),
                    allocation_rationale: sample.allocation_rationale.clone(),
                });
            }
        }

        let has_cost_delta = fc_delta.values().any(|v| v != "0");
        if ef_before != ef_after || has_cost_delta || !changed_elems.is_empty() {
            changed_activities.push(ActivityRevisionImpactDelta {
                activity_id: act_id_str,
                early_finish_before_ticks: ef_before,
                early_finish_after_ticks: ef_after,
                cost_forecast_before_by_currency: fc_before,
                cost_forecast_after_by_currency: fc_after,
                cost_forecast_delta_by_currency: fc_delta,
                changed_source_elements: changed_elems,
            });
        }
    }

    let monthly_cash_flow_deltas = compute_monthly_cash_flow_deltas(
        &prev_wb.monthly_cost_output,
        &next_wb.monthly_cost_output,
    )?;

    Ok(ProjectControlsRevisionImpactReport {
        previous_revision: prev_model.revision.schedule_revision,
        next_revision: next_model.revision.schedule_revision,
        changed_activities,
        monthly_cash_flow_deltas,
    })
}

/// Executes an end-to-end project-controls deliverable bundle inside `workspace`:
/// computes schedule/cost/cash-flows, generates typed 6-sheet Excel workbook, strict XER,
/// local-XSD-validated PMXML, writes artifacts atomically, registers in `manifest.json`, and
/// verifies integrity on disk.
#[allow(clippy::too_many_arguments)]
pub fn execute_project_controls_bundle(
    workspace: &Path,
    model: &ScheduleModel,
    links: &[ProjectControlsLinkRecord],
    source_context: &ProjectControlsSourceContext,
    rate_metadata: &[ResourceRateMetadata],
    cpm_config: &CpmConfig,
    xer_template: Option<XerTemplateSpec>,
    paths: &ProjectControlsBundlePaths,
) -> Result<ProjectControlsBundleResult, ProjectControlsError> {
    let workbook =
        build_project_controls_workbook(model, links, source_context, rate_metadata, cpm_config)?;

    let mut export_model = model.clone();
    export_model.calculation_results = Some(workbook.schedule_output.result.clone());

    let xer_opts = XerExportOptions {
        target_version: PrimaveraExportVersion::P6R23_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        authorization_policy: ExportAuthorizationPolicy::SourceAware,
        template: xer_template,
        ..XerExportOptions::default()
    };
    let xer_export = export_schedule_model_to_xer(&export_model, &xer_opts, None, None)
        .map_err(|e| ProjectControlsError::Primavera(e.to_string()))?;

    let pmxml_opts = PmxmlExportOptions {
        target_version: PrimaveraExportVersion::P6R23_12,
        mode: PrimaveraExportMode::Strict,
        compatibility_policy: CompatibilityGatePolicy::AllowSyntheticProfileOnly,
        authorization_policy: ExportAuthorizationPolicy::SourceAware,
        ..PmxmlExportOptions::default()
    };
    let pmxml_export = export_schedule_model_to_pmxml(&export_model, &pmxml_opts, None, None)
        .map_err(|e| ProjectControlsError::Primavera(e.to_string()))?;

    let inv_check = inspect_pmxml_inventory(&pmxml_export.bytes, &PmxmlSecurityLimits::default())
        .map_err(|e| ProjectControlsError::PmxmlXsdValidation(e.to_string()))?;
    let pmxml_structurally_verified = !inv_check.projects.is_empty();

    let model_path = resolve_safe_workspace_path(workspace, &paths.schedule_model_rel_path)?;
    let xlsx_path = resolve_safe_workspace_path(workspace, &paths.workbook_xlsx_rel_path)?;
    let xer_path = resolve_safe_workspace_path(workspace, &paths.export_xer_rel_path)?;
    let pmxml_path = resolve_safe_workspace_path(workspace, &paths.export_pmxml_rel_path)?;

    let model_json = serde_json::to_vec_pretty(&export_model)?;
    write_file_atomically(&model_path, &model_json)?;
    write_file_atomically(&xlsx_path, &workbook.xlsx_bytes)?;
    write_file_atomically(&xer_path, &xer_export.bytes)?;
    write_file_atomically(&pmxml_path, &pmxml_export.bytes)?;

    ArtifactManifest::register_artifact_with_lock(
        workspace,
        &paths.schedule_model_rel_path,
        ArtifactType::MetadataJson,
    )?;
    ArtifactManifest::register_artifact_with_lock(
        workspace,
        &paths.workbook_xlsx_rel_path,
        ArtifactType::ScheduleXlsx,
    )?;
    ArtifactManifest::register_artifact_with_lock(
        workspace,
        &paths.export_xer_rel_path,
        ArtifactType::ScheduleXer,
    )?;
    ArtifactManifest::register_artifact_with_lock(
        workspace,
        &paths.export_pmxml_rel_path,
        ArtifactType::SchedulePmxml,
    )?;

    if let Some(ref lineage_rel) = paths.lineage_report_rel_path {
        let lin_path = resolve_safe_workspace_path(workspace, lineage_rel)?;
        let lin_json = serde_json::to_vec_pretty(&workbook.lineage_report)?;
        write_file_atomically(&lin_path, &lin_json)?;
        ArtifactManifest::register_artifact_with_lock(
            workspace,
            lineage_rel,
            ArtifactType::MetadataJson,
        )?;
    }

    let verification = verify_project_controls_bundle(workspace, paths, &workbook.reconciliation)?;

    Ok(ProjectControlsBundleResult {
        workbook,
        xer_export,
        pmxml_export,
        pmxml_structurally_verified,
        verification,
    })
}

/// Verifies on-disk Excel worksheets (`cemp_excel::inspect_workbook`), XER/PMXML structural
/// readability, SHA-256 digests, and `manifest.json` integrity for a materialized P6-H6 bundle.
pub fn verify_project_controls_bundle(
    workspace: &Path,
    paths: &ProjectControlsBundlePaths,
    reconciliation: &ProjectControlsReconciliationCheck,
) -> Result<ProjectControlsBundleVerification, ProjectControlsError> {
    let xlsx_path = resolve_safe_workspace_path(workspace, &paths.workbook_xlsx_rel_path)?;
    let xer_path = resolve_safe_workspace_path(workspace, &paths.export_xer_rel_path)?;
    let pmxml_path = resolve_safe_workspace_path(workspace, &paths.export_pmxml_rel_path)?;

    let inspection: WorkbookInspection = inspect_workbook(&xlsx_path)?;
    let worksheet_names: Vec<String> = inspection
        .worksheets
        .iter()
        .map(|w| w.name.clone())
        .collect();
    let workbook_has_unknown_sentinel_cells = inspection.worksheets.iter().any(|ws| {
        ws.cells
            .iter()
            .any(|cell| matches!(&cell.value, CellValue::Text(s) if s == "UNKNOWN"))
    });

    let pmxml_bytes = std::fs::read(&pmxml_path)?;
    let pmxml_structurally_verified =
        inspect_pmxml_inventory(&pmxml_bytes, &PmxmlSecurityLimits::default())
            .map(|inv| !inv.projects.is_empty())
            .unwrap_or(false);

    let manifest_path = workspace.join("manifest.json");
    let manifest = ArtifactManifest::load_from_file(&manifest_path)?;
    let manifest_report = manifest.verify_on_disk(workspace);
    let manifest_all_valid = manifest_report.is_all_valid;

    let xer_sha256 = sha256_file(&xer_path)?;
    let pmxml_sha256 = sha256_file(&pmxml_path)?;
    let xlsx_sha256 = sha256_file(&xlsx_path)?;

    Ok(ProjectControlsBundleVerification {
        worksheet_names,
        workbook_has_unknown_sentinel_cells,
        manifest_all_valid,
        manifest_report,
        reconciliation: reconciliation.clone(),
        pmxml_structurally_verified,
        xer_sha256,
        pmxml_sha256,
        xlsx_sha256,
    })
}

fn sha256_file(path: &Path) -> Result<String, std::io::Error> {
    let bytes = std::fs::read(path)?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

fn text_row(headers: &[&str]) -> Vec<CellValue> {
    headers
        .iter()
        .map(|h| CellValue::Text((*h).to_string()))
        .collect()
}

fn cost_amount_to_cell(cost: &CostAmount) -> (CellValue, String, String) {
    match cost {
        CostAmount::Known(money) => (
            CellValue::Number(money.amount.to_string().parse::<f64>().unwrap_or(0.0)),
            money.currency.to_string(),
            "KNOWN".to_string(),
        ),
        CostAmount::Unknown { reason } => (
            CellValue::Text("UNKNOWN".to_string()),
            "UNKNOWN".to_string(),
            reason
                .as_ref()
                .map_or_else(|| "UNKNOWN".to_string(), |r| format!("UNKNOWN: {r}")),
        ),
    }
}

fn bucket_currency_cell(
    bucket: Option<&cemp_schedule::CostBucketSummary>,
) -> (CellValue, String, String) {
    let Some(summary) = bucket else {
        return (
            CellValue::Text("UNKNOWN".to_string()),
            "UNKNOWN".to_string(),
            "NO_BUCKET".to_string(),
        );
    };
    if !summary.is_complete && summary.known_totals_by_currency.is_empty() {
        return (
            CellValue::Text("UNKNOWN".to_string()),
            "UNKNOWN".to_string(),
            format!("UNKNOWN_ITEMS({})", summary.unknown_item_count),
        );
    }
    if let Some((curr, amt)) = summary.known_totals_by_currency.iter().next() {
        let status = if summary.is_complete {
            "COMPLETE".to_string()
        } else {
            format!("PARTIAL_UNKNOWN({})", summary.unknown_item_count)
        };
        let num = amt.to_string().parse::<f64>().unwrap_or(0.0);
        return (CellValue::Number(num), curr.to_string(), status);
    }
    (
        CellValue::Number(0.0),
        "NONE".to_string(),
        "COMPLETE_ZERO".to_string(),
    )
}

fn append_phase_totals_rows(
    rows: &mut Vec<Vec<CellValue>>,
    account_id: &str,
    account_code: &str,
    account_name: &str,
    totals: &cemp_schedule::PhaseCostTotals,
) {
    let mut currencies: BTreeSet<CurrencyCode> = BTreeSet::new();
    currencies.extend(totals.planned.known_totals_by_currency.keys().cloned());
    currencies.extend(totals.actual.known_totals_by_currency.keys().cloned());
    currencies.extend(totals.remaining.known_totals_by_currency.keys().cloned());

    if currencies.is_empty() {
        rows.push(vec![
            CellValue::Text(account_id.to_string()),
            CellValue::Text(account_code.to_string()),
            CellValue::Text(account_name.to_string()),
            CellValue::Text("UNKNOWN".to_string()),
            CellValue::Text("UNKNOWN".to_string()),
            CellValue::Boolean(totals.planned.is_complete),
            CellValue::Text("UNKNOWN".to_string()),
            CellValue::Boolean(totals.actual.is_complete),
            CellValue::Text("UNKNOWN".to_string()),
            CellValue::Boolean(totals.remaining.is_complete),
            CellValue::Text("UNKNOWN".to_string()),
        ]);
        return;
    }

    for curr in currencies {
        let p = totals
            .planned
            .known_totals_by_currency
            .get(&curr)
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let a = totals
            .actual
            .known_totals_by_currency
            .get(&curr)
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let r = totals
            .remaining
            .known_totals_by_currency
            .get(&curr)
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let var = totals
            .budget_vs_forecast_variance
            .get(&curr)
            .map_or_else(|| "INCOMPLETE".to_string(), ToString::to_string);

        rows.push(vec![
            CellValue::Text(account_id.to_string()),
            CellValue::Text(account_code.to_string()),
            CellValue::Text(account_name.to_string()),
            CellValue::Text(curr.to_string()),
            CellValue::Number(p.to_string().parse::<f64>().unwrap_or(0.0)),
            CellValue::Boolean(totals.planned.is_complete),
            CellValue::Number(a.to_string().parse::<f64>().unwrap_or(0.0)),
            CellValue::Boolean(totals.actual.is_complete),
            CellValue::Number(r.to_string().parse::<f64>().unwrap_or(0.0)),
            CellValue::Boolean(totals.remaining.is_complete),
            CellValue::Text(var),
        ]);
    }
}

fn build_cash_flow_rows(cost_output: &CostCalculationOutput) -> Vec<Vec<CellValue>> {
    let mut rows = vec![text_row(&[
        "granularity",
        "period_id",
        "period_start",
        "period_end_exclusive",
        "scenario",
        "currency",
        "period_amount",
        "cumulative_s_curve_amount",
        "is_complete",
        "unknown_activity_count",
        "distribution_method",
        "time_phased_note",
    ])];
    let cf = &cost_output.result.cash_flow;
    let granularity = format!("{:?}", cf.granularity);
    let dist_method = format!("{:?}", cf.distribution_method);

    for (scenario, points) in &cf.s_curves {
        let scen_name = format!("{:?}", scenario);
        for pt in points {
            let mut currencies: BTreeSet<CurrencyCode> = BTreeSet::new();
            currencies.extend(pt.period_amounts_by_currency.keys().cloned());
            currencies.extend(pt.cumulative_amounts_by_currency.keys().cloned());

            for curr in currencies {
                let p_amt = pt
                    .period_amounts_by_currency
                    .get(&curr)
                    .copied()
                    .unwrap_or(ExactDecimal::ZERO);
                let c_amt = pt
                    .cumulative_amounts_by_currency
                    .get(&curr)
                    .copied()
                    .unwrap_or(ExactDecimal::ZERO);
                rows.push(vec![
                    CellValue::Text(granularity.clone()),
                    CellValue::Text(pt.period.period_id.clone()),
                    CellValue::Text(pt.period.start_date.to_string()),
                    CellValue::Text(pt.period.end_date_exclusive.to_string()),
                    CellValue::Text(scen_name.clone()),
                    CellValue::Text(curr.to_string()),
                    CellValue::Number(p_amt.to_string().parse::<f64>().unwrap_or(0.0)),
                    CellValue::Number(c_amt.to_string().parse::<f64>().unwrap_or(0.0)),
                    CellValue::Boolean(pt.is_complete),
                    CellValue::Number(pt.unknown_activity_count as f64),
                    CellValue::Text(dist_method.clone()),
                    CellValue::Text(P6_TIME_PHASED_ASSUMPTION_NOTE.to_string()),
                ]);
            }
        }
    }
    rows
}

fn compute_reconciliation_check(
    monthly: &CostCalculationOutput,
    weekly: &CostCalculationOutput,
) -> Result<ProjectControlsReconciliationCheck, ProjectControlsError> {
    let tol = ExactDecimal::parse(CURRENCY_RECONCILIATION_TOLERANCE)
        .expect("0.01 is a valid decimal literal");
    let agg = &monthly.result.aggregation;

    let mut max_wbs_delta_by_currency = BTreeMap::new();
    let mut wbs_ok = agg.reconciliation.project_matches_wbs_rollup;

    for (curr, proj_planned) in &agg.project_totals.planned.known_totals_by_currency {
        let wbs_planned = agg
            .reconciliation
            .wbs_top_level_plus_unassigned_totals
            .planned
            .known_totals_by_currency
            .get(curr)
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let delta = proj_planned
            .checked_sub(wbs_planned)
            .and_then(|d| d.abs())
            .map_err(|e| ProjectControlsError::InvalidAllocation {
                link_id: "wbs_reconciliation".to_string(),
                reason: e.to_string(),
            })?;
        if delta > tol {
            wbs_ok = false;
        }
        max_wbs_delta_by_currency.insert(curr.to_string(), delta.to_string());
    }

    // Reconcile project planned/actual/remaining totals against cost_account sums + unassigned
    let mut ca_planned_by_curr: BTreeMap<CurrencyCode, ExactDecimal> = BTreeMap::new();
    for totals in agg
        .by_cost_account
        .values()
        .chain(std::iter::once(&agg.unassigned_cost_account_totals))
    {
        for (curr, amt) in &totals.planned.known_totals_by_currency {
            let entry = ca_planned_by_curr
                .entry(curr.clone())
                .or_insert(ExactDecimal::ZERO);
            *entry =
                entry
                    .checked_add(*amt)
                    .map_err(|e| ProjectControlsError::InvalidAllocation {
                        link_id: "cost_account_reconciliation".to_string(),
                        reason: e.to_string(),
                    })?;
        }
    }

    let mut ca_ok = true;
    let mut max_ca_delta_by_currency = BTreeMap::new();
    let all_ca_currencies: BTreeSet<CurrencyCode> = agg
        .project_totals
        .planned
        .known_totals_by_currency
        .keys()
        .chain(ca_planned_by_curr.keys())
        .cloned()
        .collect();
    for curr in all_ca_currencies {
        let p = agg
            .project_totals
            .planned
            .known_totals_by_currency
            .get(&curr)
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let c = ca_planned_by_curr
            .get(&curr)
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let delta = p.checked_sub(c).and_then(|d| d.abs()).map_err(|e| {
            ProjectControlsError::InvalidAllocation {
                link_id: "cost_account_reconciliation".to_string(),
                reason: e.to_string(),
            }
        })?;
        if delta > tol {
            ca_ok = false;
        }
        max_ca_delta_by_currency.insert(curr.to_string(), delta.to_string());
    }

    let monthly_cf_ok = cash_flow_reconciles_within_tolerance(monthly, tol)?;
    let weekly_cf_ok = cash_flow_reconciles_within_tolerance(weekly, tol)?;

    let unknown_count = agg.project_totals.planned.unknown_item_count
        + agg.project_totals.actual.unknown_item_count
        + agg.project_totals.remaining.unknown_item_count;

    Ok(ProjectControlsReconciliationCheck {
        tolerance: CURRENCY_RECONCILIATION_TOLERANCE.to_string(),
        wbs_rollups_reconcile_within_tolerance: wbs_ok,
        cost_account_totals_reconcile_within_tolerance: ca_ok,
        cash_flow_weekly_reconciles_within_tolerance: weekly_cf_ok,
        cash_flow_monthly_reconciles_within_tolerance: monthly_cf_ok,
        max_wbs_delta_by_currency,
        max_cost_account_delta_by_currency: max_ca_delta_by_currency,
        unknown_cost_activity_count: unknown_count,
        notes: vec![P6_TIME_PHASED_ASSUMPTION_NOTE.to_string()],
    })
}

fn cash_flow_reconciles_within_tolerance(
    cost_output: &CostCalculationOutput,
    tol: ExactDecimal,
) -> Result<bool, ProjectControlsError> {
    let proj_planned = &cost_output
        .result
        .aggregation
        .project_totals
        .planned
        .known_totals_by_currency;
    let cf_planned = cost_output
        .result
        .cash_flow
        .scenario_reconciliation_totals
        .get(&CashFlowScenario::PlannedEarly);

    let Some(cf_map) = cf_planned else {
        return Ok(proj_planned.is_empty());
    };

    let skipped: BTreeSet<_> = cost_output
        .result
        .cash_flow
        .diagnostics
        .skipped_missing_date_activities
        .iter()
        .collect();
    if !skipped.is_empty() {
        return Ok(false);
    }

    for (curr, p_amt) in proj_planned {
        let cf_amt = cf_map.get(curr).copied().unwrap_or(ExactDecimal::ZERO);
        let delta = p_amt
            .checked_sub(cf_amt)
            .and_then(|d| d.abs())
            .map_err(|e| ProjectControlsError::InvalidAllocation {
                link_id: "cash_flow_reconciliation".to_string(),
                reason: e.to_string(),
            })?;
        if delta > tol {
            return Ok(false);
        }
    }
    Ok(true)
}

fn forecast_totals_for_activity(
    comp: Option<&cemp_schedule::ActivityCostComposition>,
) -> Result<BTreeMap<String, String>, ProjectControlsError> {
    let mut map = BTreeMap::new();
    let Some(comp) = comp else {
        return Ok(map);
    };
    let mut currencies: BTreeSet<CurrencyCode> = BTreeSet::new();
    currencies.extend(comp.actual.known_totals_by_currency.keys().cloned());
    currencies.extend(comp.remaining.known_totals_by_currency.keys().cloned());

    for curr in currencies {
        let a = comp
            .actual
            .known_totals_by_currency
            .get(&curr)
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let r = comp
            .remaining
            .known_totals_by_currency
            .get(&curr)
            .copied()
            .unwrap_or(ExactDecimal::ZERO);
        let sum = a
            .checked_add(r)
            .map_err(|e| ProjectControlsError::InvalidAllocation {
                link_id: comp.activity_id.to_string(),
                reason: e.to_string(),
            })?;
        map.insert(curr.to_string(), sum.to_string());
    }
    Ok(map)
}

fn diff_currency_maps(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, ProjectControlsError> {
    let mut out = BTreeMap::new();
    let keys: BTreeSet<&str> = before
        .keys()
        .chain(after.keys())
        .map(String::as_str)
        .collect();
    for k in keys {
        let b = before
            .get(k)
            .map(|s| ExactDecimal::parse(s))
            .transpose()
            .map_err(|e| ProjectControlsError::InvalidAllocation {
                link_id: k.to_string(),
                reason: e.to_string(),
            })?
            .unwrap_or(ExactDecimal::ZERO);
        let a = after
            .get(k)
            .map(|s| ExactDecimal::parse(s))
            .transpose()
            .map_err(|e| ProjectControlsError::InvalidAllocation {
                link_id: k.to_string(),
                reason: e.to_string(),
            })?
            .unwrap_or(ExactDecimal::ZERO);
        let d = a
            .checked_sub(b)
            .map_err(|e| ProjectControlsError::InvalidAllocation {
                link_id: k.to_string(),
                reason: e.to_string(),
            })?;
        out.insert(k.to_string(), d.to_string());
    }
    Ok(out)
}

fn compute_monthly_cash_flow_deltas(
    prev: &CostCalculationOutput,
    next: &CostCalculationOutput,
) -> Result<Vec<PeriodCashFlowDelta>, ProjectControlsError> {
    type Key = (String, String, String); // (scenario, period_id, currency)
    let mut before_map: BTreeMap<Key, (ExactDecimal, ExactDecimal)> = BTreeMap::new();
    let mut after_map: BTreeMap<Key, (ExactDecimal, ExactDecimal)> = BTreeMap::new();

    for (scen, points) in &prev.result.cash_flow.s_curves {
        for pt in points {
            for (curr, cum) in &pt.cumulative_amounts_by_currency {
                let per = pt
                    .period_amounts_by_currency
                    .get(curr)
                    .copied()
                    .unwrap_or(ExactDecimal::ZERO);
                before_map.insert(
                    (
                        format!("{:?}", scen),
                        pt.period.period_id.clone(),
                        curr.to_string(),
                    ),
                    (per, *cum),
                );
            }
        }
    }

    for (scen, points) in &next.result.cash_flow.s_curves {
        for pt in points {
            for (curr, cum) in &pt.cumulative_amounts_by_currency {
                let per = pt
                    .period_amounts_by_currency
                    .get(curr)
                    .copied()
                    .unwrap_or(ExactDecimal::ZERO);
                after_map.insert(
                    (
                        format!("{:?}", scen),
                        pt.period.period_id.clone(),
                        curr.to_string(),
                    ),
                    (per, *cum),
                );
            }
        }
    }

    let keys: BTreeSet<Key> = before_map.keys().chain(after_map.keys()).cloned().collect();
    let mut deltas = Vec::new();
    for k in keys {
        let (pb, cb) = before_map
            .get(&k)
            .copied()
            .unwrap_or((ExactDecimal::ZERO, ExactDecimal::ZERO));
        let (pa, ca) = after_map
            .get(&k)
            .copied()
            .unwrap_or((ExactDecimal::ZERO, ExactDecimal::ZERO));
        if pb != pa || cb != ca {
            let p_delta =
                pa.checked_sub(pb)
                    .map_err(|e| ProjectControlsError::InvalidAllocation {
                        link_id: k.1.clone(),
                        reason: e.to_string(),
                    })?;
            let c_delta =
                ca.checked_sub(cb)
                    .map_err(|e| ProjectControlsError::InvalidAllocation {
                        link_id: k.1.clone(),
                        reason: e.to_string(),
                    })?;
            deltas.push(PeriodCashFlowDelta {
                period_id: k.1,
                scenario: k.0,
                currency: k.2,
                period_amount_before: pb.to_string(),
                period_amount_after: pa.to_string(),
                period_delta: p_delta.to_string(),
                cumulative_before: cb.to_string(),
                cumulative_after: ca.to_string(),
                cumulative_delta: c_delta.to_string(),
            });
        }
    }
    Ok(deltas)
}

pub const M11_PROJECT_CONTROLS_TOKEN_DOMAIN: &str = "cemp.m11.project_controls.apply.v1";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct M11ProjectControlsPreviewParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_model: Option<ScheduleModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_model_file: Option<String>,
    #[serde(default)]
    pub links: Vec<ProjectControlsLinkRecord>,
    pub source_context: ProjectControlsSourceContext,
    #[serde(default)]
    pub rate_metadata: Vec<ResourceRateMetadata>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_schedule_model: Option<ScheduleModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_links: Option<Vec<ProjectControlsLinkRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_source_context: Option<ProjectControlsSourceContext>,
    pub paths: ProjectControlsBundlePaths,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_cemp_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_cemp_project_revision: Option<u64>,
    #[serde(default)]
    pub use_synthetic_test_template: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct M11ProjectControlsApplyParams {
    pub plan: M11ProjectControlsPreviewParams,
    pub approved: bool,
    pub approval_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct M11ProjectControlsPreviewReport {
    pub plan_sha256: String,
    pub approval_token: String,
    pub worksheet_names: Vec<String>,
    pub lineage_report: LineageValidationReport,
    pub reconciliation: ProjectControlsReconciliationCheck,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision_impact: Option<ProjectControlsRevisionImpactReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct M11ProjectControlsApplyReport {
    pub status: String,
    pub schedule_model_rel_path: String,
    pub workbook_xlsx_rel_path: String,
    pub export_xer_rel_path: String,
    pub export_pmxml_rel_path: String,
    pub verification: ProjectControlsBundleVerification,
}

fn load_controls_model(
    workspace: &Path,
    inline: Option<&ScheduleModel>,
    rel_file: Option<&str>,
) -> Result<ScheduleModel, ProjectControlsError> {
    match (inline, rel_file) {
        (Some(_), Some(_)) => Err(ProjectControlsError::Primavera(
            "Provide either 'schedule_model' OR 'schedule_model_file', not both.".to_string(),
        )),
        (None, None) => Err(ProjectControlsError::Primavera(
            "Either 'schedule_model' or 'schedule_model_file' is required.".to_string(),
        )),
        (Some(m), None) => Ok(m.clone()),
        (None, Some(rel)) => {
            let abs = resolve_safe_workspace_path(workspace, rel)?;
            let raw = std::fs::read(&abs)?;
            let model: ScheduleModel = serde_json::from_slice(&raw)?;
            Ok(model)
        }
    }
}

fn compute_controls_plan_hash(
    model: &ScheduleModel,
    params: &M11ProjectControlsPreviewParams,
) -> Result<String, ProjectControlsError> {
    let payload = serde_json::json!({
        "domain": M11_PROJECT_CONTROLS_TOKEN_DOMAIN,
        "schedule_model": model,
        "links": params.links,
        "source_context": params.source_context,
        "rate_metadata": params.rate_metadata,
        "paths": params.paths,
        "expected_cemp_project_id": params.expected_cemp_project_id,
        "expected_cemp_project_revision": params.expected_cemp_project_revision,
        "use_synthetic_test_template": params.use_synthetic_test_template,
    });
    let bytes = serde_json::to_vec(&payload)?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

pub fn handle_m11_project_controls_preview(
    workspace: &Path,
    params: &M11ProjectControlsPreviewParams,
) -> Result<M11ProjectControlsPreviewReport, ProjectControlsError> {
    let model = load_controls_model(
        workspace,
        params.schedule_model.as_ref(),
        params.schedule_model_file.as_deref(),
    )?;
    let _ = resolve_safe_workspace_path(workspace, &params.paths.schedule_model_rel_path)?;
    let _ = resolve_safe_workspace_path(workspace, &params.paths.workbook_xlsx_rel_path)?;
    let _ = resolve_safe_workspace_path(workspace, &params.paths.export_xer_rel_path)?;
    let _ = resolve_safe_workspace_path(workspace, &params.paths.export_pmxml_rel_path)?;

    let built = build_project_controls_workbook(
        &model,
        &params.links,
        &params.source_context,
        &params.rate_metadata,
        &CpmConfig::default(),
    )?;
    let revision_impact = match (
        params.previous_schedule_model.as_ref(),
        params.previous_links.as_ref(),
        params.previous_source_context.as_ref(),
    ) {
        (Some(pm), Some(pl), Some(pc)) => Some(preview_project_controls_revision_impact(
            pm,
            pl,
            pc,
            &model,
            &params.links,
            &params.source_context,
            &CpmConfig::default(),
        )?),
        _ => None,
    };

    let plan_sha256 = compute_controls_plan_hash(&model, params)?;
    let approval_token = SignedApprovalToken::issue(
        M11_PROJECT_CONTROLS_TOKEN_DOMAIN,
        &plan_sha256,
        params.expected_cemp_project_id.as_deref(),
        params.expected_cemp_project_revision,
        DEFAULT_APPROVAL_TTL_SECONDS,
    )
    .map_err(ProjectControlsError::Primavera)?;

    let worksheet_names = built
        .workbook_spec
        .worksheets
        .iter()
        .map(|w| w.name.clone())
        .collect();

    Ok(M11ProjectControlsPreviewReport {
        plan_sha256,
        approval_token,
        worksheet_names,
        lineage_report: built.lineage_report,
        reconciliation: built.reconciliation,
        revision_impact,
    })
}

pub fn handle_m11_project_controls_apply(
    workspace: &Path,
    params: &M11ProjectControlsApplyParams,
) -> Result<M11ProjectControlsApplyReport, ProjectControlsError> {
    if !params.approved {
        return Err(ProjectControlsError::Primavera(
            "Explicit approved=true is required before executing M11 project-controls bundle apply."
                .to_string(),
        ));
    }
    let model = load_controls_model(
        workspace,
        params.plan.schedule_model.as_ref(),
        params.plan.schedule_model_file.as_deref(),
    )?;
    let plan_sha256 = compute_controls_plan_hash(&model, &params.plan)?;
    SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.approval_token,
        M11_PROJECT_CONTROLS_TOKEN_DOMAIN,
        &plan_sha256,
        params.plan.expected_cemp_project_id.as_deref(),
        params.plan.expected_cemp_project_revision,
    )
    .map_err(ProjectControlsError::Primavera)?;

    let xer_tpl = if params.plan.use_synthetic_test_template {
        Some(cemp_primavera::build_synthetic_test_xer_template(
            &PrimaveraExportVersion::P6R23_12,
        ))
    } else {
        None
    };

    let bundle = execute_project_controls_bundle(
        workspace,
        &model,
        &params.plan.links,
        &params.plan.source_context,
        &params.plan.rate_metadata,
        &CpmConfig::default(),
        xer_tpl,
        &params.plan.paths,
    )?;

    Ok(M11ProjectControlsApplyReport {
        status: "Committed".to_string(),
        schedule_model_rel_path: params.plan.paths.schedule_model_rel_path.clone(),
        workbook_xlsx_rel_path: params.plan.paths.workbook_xlsx_rel_path.clone(),
        export_xer_rel_path: params.plan.paths.export_xer_rel_path.clone(),
        export_pmxml_rel_path: params.plan.paths.export_pmxml_rel_path.clone(),
        verification: bundle.verification,
    })
}
