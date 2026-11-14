//! High-level schedule validation, calculation orchestration, diagnostics, and provenance.
//!
//! Coordinates [`ScheduleModel`] validation, [`crate::cpm::run_cpm`], deterministic
//! result hashing (invariant to wall-clock `calculated_at`), and revision/hash
//! provenance verification.

use crate::constraints_engine::ConstraintDeviation;
use crate::cpm::{compute_input_model_sha256, run_cpm, CpmConfig, CpmError};
use crate::ids::{ActivityId, DependencyId, ProjectId};
use crate::result::ScheduleCalculationResult;
use crate::schema::{ScheduleModel, ScheduleSchemaError};
use crate::time::TimestampUtc;
use crate::validation::ScheduleValidationError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use thiserror::Error;

/// Severity level for calculation diagnostics produced alongside a CPM run.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Info,
    Warning,
}

/// Structured non-fatal observation emitted during schedule calculation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationDiagnostic {
    pub severity: DiagnosticSeverity,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    pub message: String,
}

/// Errors raised by high-level schedule orchestration or provenance verification.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ScheduleEngineError {
    #[error(transparent)]
    Validation(#[from] ScheduleValidationError),
    #[error(transparent)]
    Cpm(#[from] CpmError),
    #[error("Schedule schema error: {0}")]
    Schema(String),
    #[error("Result serialization error: {0}")]
    Serialization(String),
    #[error(
        "Calculation result belongs to project '{result_project}', expected '{expected_project}'"
    )]
    ProjectMismatch {
        result_project: ProjectId,
        expected_project: ProjectId,
    },
    #[error(
        "Stale calculation revision: result was computed for schedule_revision {result_revision}, model is at {model_revision}"
    )]
    StaleRevision {
        result_revision: u64,
        model_revision: u64,
    },
    #[error(
        "Stale model content hash: result bound to '{result_sha256}', current inputs hash to '{model_sha256}'"
    )]
    StaleModelHash {
        result_sha256: String,
        model_sha256: String,
    },
}

impl From<ScheduleSchemaError> for ScheduleEngineError {
    fn from(err: ScheduleSchemaError) -> Self {
        Self::Schema(err.to_string())
    }
}

/// Complete deterministic CPM calculation output including diagnostics and provenance hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleCalculationOutput {
    pub result: ScheduleCalculationResult,
    /// Deterministic SHA-256 of canonicalized `result` excluding wall-clock `calculated_at`.
    pub canonical_result_sha256: String,
    pub critical_activity_ids: BTreeSet<ActivityId>,
    pub critical_dependency_ids: BTreeSet<DependencyId>,
    pub critical_paths_truncated: bool,
    pub constraint_deviations: Vec<ConstraintDeviation>,
    pub diagnostics: Vec<CalculationDiagnostic>,
}

/// Stateless entry point for deterministic schedule validation, CPM calculation, and provenance verification.
pub struct ScheduleEngine;

impl ScheduleEngine {
    /// Validates `model` and calculates the schedule using default [`CpmConfig`].
    pub fn calculate(
        model: &ScheduleModel,
    ) -> Result<ScheduleCalculationOutput, ScheduleEngineError> {
        Self::calculate_with_config(model, &CpmConfig::default())
    }

    /// Validates `model` and calculates the schedule using explicit `config`.
    pub fn calculate_with_config(
        model: &ScheduleModel,
        config: &CpmConfig,
    ) -> Result<ScheduleCalculationOutput, ScheduleEngineError> {
        let mut input_model = model.clone();
        input_model.calculation_results = None;
        input_model.validate_strict()?;

        let computation = run_cpm(&input_model, config)?;
        let canonical_result_sha256 = compute_canonical_result_sha256(&computation.result)?;

        let mut diagnostics = Vec::new();
        if computation.critical_paths_truncated {
            diagnostics.push(CalculationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                code: "CRITICAL_PATHS_TRUNCATED".to_string(),
                entity_id: None,
                message: format!(
                    "Critical path enumeration truncated at max_critical_paths={}",
                    config.max_critical_paths
                ),
            });
        }
        for dev in &computation.constraint_deviations {
            diagnostics.push(CalculationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                code: "PREFERRED_CONSTRAINT_DEVIATION".to_string(),
                entity_id: dev.activity_id.as_ref().map(|id| id.as_str().to_string()),
                message: dev.message.clone(),
            });
        }

        let neg_float_count = computation
            .result
            .activity_results
            .values()
            .filter(|r| r.total_float.is_negative())
            .count();
        if neg_float_count > 0 {
            diagnostics.push(CalculationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                code: "NEGATIVE_FLOAT_DETECTED".to_string(),
                entity_id: None,
                message: format!(
                    "{} activity(ies) exhibit negative total float against finish targets or hard deadlines",
                    neg_float_count
                ),
            });
        }

        Ok(ScheduleCalculationOutput {
            result: computation.result,
            canonical_result_sha256,
            critical_activity_ids: computation.critical_activity_ids,
            critical_dependency_ids: computation.critical_dependency_ids,
            critical_paths_truncated: computation.critical_paths_truncated,
            constraint_deviations: computation.constraint_deviations,
            diagnostics,
        })
    }

    /// Verifies that `result` matches `model`'s project identity, revision number, and input SHA-256.
    pub fn verify_provenance(
        model: &ScheduleModel,
        result: &ScheduleCalculationResult,
    ) -> Result<(), ScheduleEngineError> {
        if result.project_id != model.project.project_id {
            return Err(ScheduleEngineError::ProjectMismatch {
                result_project: result.project_id.clone(),
                expected_project: model.project.project_id.clone(),
            });
        }
        if result.source_schedule_revision != model.revision.schedule_revision {
            return Err(ScheduleEngineError::StaleRevision {
                result_revision: result.source_schedule_revision,
                model_revision: model.revision.schedule_revision,
            });
        }
        let expected_sha256 = compute_input_model_sha256(model)?;
        if result.source_model_sha256 != expected_sha256 {
            return Err(ScheduleEngineError::StaleModelHash {
                result_sha256: result.source_model_sha256.clone(),
                model_sha256: expected_sha256,
            });
        }
        Ok(())
    }
}

/// Validates and calculates a schedule with default settings.
pub fn calculate_schedule(
    model: &ScheduleModel,
) -> Result<ScheduleCalculationOutput, ScheduleEngineError> {
    ScheduleEngine::calculate(model)
}

/// Validates and calculates a schedule with custom [`CpmConfig`].
pub fn calculate_schedule_with_config(
    model: &ScheduleModel,
    config: &CpmConfig,
) -> Result<ScheduleCalculationOutput, ScheduleEngineError> {
    ScheduleEngine::calculate_with_config(model, config)
}

/// Computes a deterministic SHA-256 hash of `result`, normalizing `calculated_at`
/// to Unix epoch `0` and sorting path collections so wall-clock timestamps and
/// non-semantic vector ordering do not perturb the digest.
pub fn compute_canonical_result_sha256(
    result: &ScheduleCalculationResult,
) -> Result<String, ScheduleEngineError> {
    let mut normalized = result.clone();
    normalized.metadata.calculated_at =
        TimestampUtc::from_ymd_hms(1970, 1, 1, 0, 0, 0).expect("Unix epoch is valid");
    for act in normalized.activity_results.values_mut() {
        act.critical_path_ids.sort();
    }
    normalized
        .critical_paths
        .sort_by(|a, b| a.critical_path_id.cmp(&b.critical_path_id));
    let bytes = serde_json::to_vec(&normalized)
        .map_err(|e| ScheduleEngineError::Serialization(e.to_string()))?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}
