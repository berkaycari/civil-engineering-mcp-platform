//! High-level budget, resource cost, FX, aggregation, and cash-flow orchestration.
//!
//! Coordinates strict model validation, stale-CPM provenance checks, resource
//! assignment costing, non-double-counted activity composition, multi-level
//! budget aggregation, time-phased cash flows / S-curves, and canonical SHA-256
//! result hashing.

use crate::analysis::{
    compute_canonical_result_sha256, CalculationDiagnostic, DiagnosticSeverity, ScheduleEngine,
    ScheduleEngineError,
};
use crate::budget_engine::{
    compose_activity_costs, BudgetError, ControlVsResourceVariance, CostCompositionPolicy,
};
use crate::calendar_engine::{CalendarEngineError, CalendarRegistry};
use crate::cash_flow::{compute_cash_flows, CashFlowConfig, CashFlowError, CashFlowResult};
use crate::cost_aggregation::{
    aggregate_project_costs, CostAggregationError, CostAggregationReport,
};
use crate::cpm::{compute_input_model_sha256, CpmConfig};
use crate::fx::{FxConfig, FxConverter, FxError};
use crate::ids::ProjectId;
use crate::resource_cost::{
    evaluate_resource_assignments, ActualRateAssumptionPolicy, EvaluatedAssignmentCost,
    ResourceCostError,
};
use crate::result::ScheduleCalculationResult;
use crate::schema::{ScheduleModel, ScheduleSchemaError};
use crate::time::TimestampUtc;
use crate::validation::ScheduleValidationError;
use chrono::Utc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Current canonical schema version for [`CostCalculationResult`].
pub const COST_CALCULATION_RESULT_SCHEMA_VERSION: &str = "cemp.schedule.cost_result.v1";

/// Canonical engine identifier recorded in cost calculation provenance.
pub const COST_ENGINE_NAME: &str = "cemp-schedule-cost";

/// Package version recorded in cost calculation provenance.
pub const COST_ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Configuration controlling a complete M7.3 cost and cash-flow calculation run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostEngineConfig {
    pub actual_rate_policy: ActualRateAssumptionPolicy,
    pub composition_policy: CostCompositionPolicy,
    /// Optional base/reporting FX configuration; when `None`, currencies remain un-converted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx: Option<FxConfig>,
    pub cash_flow: CashFlowConfig,
    /// CPM configuration used only when `model.calculation_results` is absent.
    #[serde(skip)]
    pub cpm: CpmConfig,
    /// Optional explicit calculation timestamp; when `None`, wall-clock UTC time is recorded
    /// without affecting [`CostCalculationOutput::canonical_cost_result_sha256`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculated_at: Option<TimestampUtc>,
}

impl Default for CostEngineConfig {
    fn default() -> Self {
        Self {
            actual_rate_policy: ActualRateAssumptionPolicy::AllowStaticResourceRateWithAudit,
            composition_policy: CostCompositionPolicy::ResourceDetailTakesPrecedence,
            fx: None,
            cash_flow: CashFlowConfig::default(),
            cpm: CpmConfig::default(),
            calculated_at: None,
        }
    }
}

/// Errors raised by high-level cost/cash-flow orchestration or provenance verification.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum CostEngineError {
    #[error(transparent)]
    Validation(#[from] ScheduleValidationError),
    #[error(transparent)]
    Schedule(#[from] ScheduleEngineError),
    #[error(transparent)]
    Calendar(#[from] CalendarEngineError),
    #[error(transparent)]
    ResourceCost(#[from] ResourceCostError),
    #[error(transparent)]
    Fx(#[from] FxError),
    #[error(transparent)]
    Budget(#[from] BudgetError),
    #[error(transparent)]
    Aggregation(#[from] CostAggregationError),
    #[error(transparent)]
    CashFlow(#[from] CashFlowError),
    #[error("Schedule schema error: {0}")]
    Schema(String),
    #[error("Result serialization error: {0}")]
    Serialization(String),
    #[error("Unsupported cost result schema_version '{found}'; expected '{expected}'")]
    UnsupportedSchemaVersion { found: String, expected: String },
    #[error("Cost result belongs to project '{result_project}', expected '{expected_project}'")]
    ProjectMismatch {
        result_project: ProjectId,
        expected_project: ProjectId,
    },
    #[error(
        "Stale cost result revision: result was computed for schedule_revision {result_revision}, model is at {model_revision}"
    )]
    StaleRevision {
        result_revision: u64,
        model_revision: u64,
    },
    #[error(
        "Stale model content hash in cost result: result bound to '{result_sha256}', current inputs hash to '{model_sha256}'"
    )]
    StaleModelHash {
        result_sha256: String,
        model_sha256: String,
    },
    #[error(
        "Stale CPM result hash in cost result: bound to '{cost_cpm_sha256}', supplied CPM hashes to '{actual_cpm_sha256}'"
    )]
    StaleCpmResultHash {
        cost_cpm_sha256: String,
        actual_cpm_sha256: String,
    },
}

impl From<ScheduleSchemaError> for CostEngineError {
    fn from(err: ScheduleSchemaError) -> Self {
        Self::Schema(err.to_string())
    }
}

/// Revision and hash provenance metadata binding cost results to exact inputs and CPM state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostCalculationProvenance {
    pub schema_version: String,
    pub engine_name: String,
    pub engine_version: String,
    pub project_id: ProjectId,
    pub source_schedule_revision: u64,
    pub source_model_sha256: String,
    pub cpm_result_sha256: String,
    pub cpm_engine_name: String,
    pub cpm_engine_version: String,
    pub calculated_at: TimestampUtc,
}

/// Complete deterministic budget, cost aggregation, FX, and cash-flow result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostCalculationResult {
    pub provenance: CostCalculationProvenance,
    pub config: CostEngineConfig,
    pub assignment_costs: Vec<EvaluatedAssignmentCost>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub control_vs_resource_variances: Vec<ControlVsResourceVariance>,
    pub aggregation: CostAggregationReport,
    pub cash_flow: CashFlowResult,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<CalculationDiagnostic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Complete M7.3 calculation output paired with its canonical SHA-256 fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostCalculationOutput {
    pub result: CostCalculationResult,
    /// Deterministic SHA-256 of canonicalized [`CostCalculationResult`] excluding
    /// wall-clock `calculated_at` timestamps.
    pub canonical_cost_result_sha256: String,
}

/// Stateless entry point for deterministic schedule costing, cash flow, and provenance verification.
pub struct CostEngine;

impl CostEngine {
    /// Validates `model`, calculates CPM if missing (or verifies existing CPM), and
    /// computes complete budget, aggregation, and cash-flow results with default config.
    pub fn calculate(model: &ScheduleModel) -> Result<CostCalculationOutput, CostEngineError> {
        Self::calculate_with_config(model, &CostEngineConfig::default())
    }

    /// Validates `model`, calculates CPM if missing (or verifies existing CPM), and
    /// computes complete budget, aggregation, and cash-flow results using `config`.
    pub fn calculate_with_config(
        model: &ScheduleModel,
        config: &CostEngineConfig,
    ) -> Result<CostCalculationOutput, CostEngineError> {
        if let Some(existing_cpm) = &model.calculation_results {
            Self::calculate_with_cpm(model, existing_cpm, config)
        } else {
            let cpm_output = ScheduleEngine::calculate_with_config(model, &config.cpm)?;
            Self::calculate_with_cpm(model, &cpm_output.result, config)
        }
    }

    /// Computes complete budget, aggregation, and cash-flow results against an explicit
    /// [`ScheduleCalculationResult`], verifying that the CPM result is not stale.
    pub fn calculate_with_cpm(
        model: &ScheduleModel,
        cpm: &ScheduleCalculationResult,
        config: &CostEngineConfig,
    ) -> Result<CostCalculationOutput, CostEngineError> {
        let mut input_model = model.clone();
        input_model.calculation_results = None;
        input_model.validate_strict()?;

        // Reject stale or cross-project CPM results deterministically.
        ScheduleEngine::verify_provenance(&input_model, cpm)?;

        let source_model_sha256 = compute_input_model_sha256(&input_model)?;
        let cpm_result_sha256 = compute_canonical_result_sha256(cpm)?;
        let registry = CalendarRegistry::from_model(&input_model)?;

        let fx_converter = config
            .fx
            .as_ref()
            .map(|fx_cfg| FxConverter::new(&input_model.exchange_rates, fx_cfg.clone()))
            .transpose()?;

        let (assignment_costs, resource_diagnostics) = evaluate_resource_assignments(
            &input_model.resources,
            &input_model.resource_assignments,
            config.actual_rate_policy,
        )?;

        let composed = compose_activity_costs(
            &input_model,
            &assignment_costs,
            config.composition_policy,
            fx_converter.as_ref(),
        )?;

        let aggregation = aggregate_project_costs(
            &input_model,
            &composed,
            &assignment_costs,
            fx_converter.as_ref(),
        )?;

        let cash_flow =
            compute_cash_flows(&input_model, cpm, &composed, &registry, &config.cash_flow)?;

        let mut diagnostics = Vec::new();
        for d in &resource_diagnostics {
            diagnostics.push(CalculationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                code: d.code.clone(),
                entity_id: Some(d.assignment_id.as_str().to_string()),
                message: d.message.clone(),
            });
        }
        for d in &composed.diagnostics {
            diagnostics.push(CalculationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                code: d.code.clone(),
                entity_id: Some(d.activity_id.as_str().to_string()),
                message: d.message.clone(),
            });
        }
        for n in &cash_flow.diagnostics.notices {
            diagnostics.push(CalculationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                code: n.code.clone(),
                entity_id: Some(n.activity_id.as_str().to_string()),
                message: n.message.clone(),
            });
        }
        if !aggregation.reconciliation.project_matches_wbs_rollup {
            diagnostics.push(CalculationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                code: "WBS_PROJECT_RECONCILIATION_MISMATCH".to_string(),
                entity_id: None,
                message: "Top-level WBS rollup plus unassigned WBS differs from project totals"
                    .to_string(),
            });
        }

        // Canonical deterministic ordering of diagnostics and warnings.
        diagnostics.sort_by(|a, b| {
            a.code
                .cmp(&b.code)
                .then_with(|| a.entity_id.cmp(&b.entity_id))
                .then_with(|| a.message.cmp(&b.message))
        });

        let warnings: Vec<String> = diagnostics
            .iter()
            .map(|d| match &d.entity_id {
                Some(id) => format!("[{}:{}] {}", d.code, id, d.message),
                None => format!("[{}] {}", d.code, d.message),
            })
            .collect();

        let calculated_at = config
            .calculated_at
            .unwrap_or_else(|| TimestampUtc(Utc::now()));

        let result = CostCalculationResult {
            provenance: CostCalculationProvenance {
                schema_version: COST_CALCULATION_RESULT_SCHEMA_VERSION.to_string(),
                engine_name: COST_ENGINE_NAME.to_string(),
                engine_version: COST_ENGINE_VERSION.to_string(),
                project_id: input_model.project.project_id.clone(),
                source_schedule_revision: input_model.revision.schedule_revision,
                source_model_sha256,
                cpm_result_sha256,
                cpm_engine_name: cpm.metadata.engine_name.clone(),
                cpm_engine_version: cpm.metadata.engine_version.clone(),
                calculated_at,
            },
            config: config.clone(),
            assignment_costs,
            control_vs_resource_variances: composed.variances,
            aggregation,
            cash_flow,
            diagnostics,
            warnings,
        };

        let canonical_cost_result_sha256 = compute_canonical_cost_result_sha256(&result)?;

        Ok(CostCalculationOutput {
            result,
            canonical_cost_result_sha256,
        })
    }

    /// Verifies that `cost_result` matches `model`'s schema version, project identity,
    /// schedule revision, input content SHA-256, and optional CPM result hash.
    pub fn verify_provenance(
        model: &ScheduleModel,
        cpm: Option<&ScheduleCalculationResult>,
        cost_result: &CostCalculationResult,
    ) -> Result<(), CostEngineError> {
        if cost_result.provenance.schema_version != COST_CALCULATION_RESULT_SCHEMA_VERSION {
            return Err(CostEngineError::UnsupportedSchemaVersion {
                found: cost_result.provenance.schema_version.clone(),
                expected: COST_CALCULATION_RESULT_SCHEMA_VERSION.to_string(),
            });
        }
        if cost_result.provenance.project_id != model.project.project_id {
            return Err(CostEngineError::ProjectMismatch {
                result_project: cost_result.provenance.project_id.clone(),
                expected_project: model.project.project_id.clone(),
            });
        }
        if cost_result.provenance.source_schedule_revision != model.revision.schedule_revision {
            return Err(CostEngineError::StaleRevision {
                result_revision: cost_result.provenance.source_schedule_revision,
                model_revision: model.revision.schedule_revision,
            });
        }
        let expected_sha256 = compute_input_model_sha256(model)?;
        if cost_result.provenance.source_model_sha256 != expected_sha256 {
            return Err(CostEngineError::StaleModelHash {
                result_sha256: cost_result.provenance.source_model_sha256.clone(),
                model_sha256: expected_sha256,
            });
        }
        if let Some(cpm_res) = cpm {
            ScheduleEngine::verify_provenance(model, cpm_res)?;
            let actual_cpm_sha256 = compute_canonical_result_sha256(cpm_res)?;
            if cost_result.provenance.cpm_result_sha256 != actual_cpm_sha256 {
                return Err(CostEngineError::StaleCpmResultHash {
                    cost_cpm_sha256: cost_result.provenance.cpm_result_sha256.clone(),
                    actual_cpm_sha256,
                });
            }
        }
        Ok(())
    }
}

/// Computes deterministic costs and cash flows using default configuration.
pub fn calculate_project_costs(
    model: &ScheduleModel,
) -> Result<CostCalculationOutput, CostEngineError> {
    CostEngine::calculate(model)
}

/// Computes deterministic costs and cash flows using explicit configuration.
pub fn calculate_project_costs_with_config(
    model: &ScheduleModel,
    config: &CostEngineConfig,
) -> Result<CostCalculationOutput, CostEngineError> {
    CostEngine::calculate_with_config(model, config)
}

/// Computes a deterministic SHA-256 digest of `result`, normalizing `calculated_at`
/// to Unix epoch `0` so wall-clock timestamps do not alter the canonical fingerprint.
pub fn compute_canonical_cost_result_sha256(
    result: &CostCalculationResult,
) -> Result<String, CostEngineError> {
    let mut normalized = result.clone();
    let epoch = TimestampUtc::from_ymd_hms(1970, 1, 1, 0, 0, 0).expect("Unix epoch is valid");
    normalized.provenance.calculated_at = epoch;
    normalized.config.calculated_at = None;
    let bytes = serde_json::to_vec(&normalized)
        .map_err(|e| CostEngineError::Serialization(e.to_string()))?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}
