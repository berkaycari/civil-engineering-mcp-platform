//! # Vendor-Neutral Dynamic Analysis Results & EngineeringTable Normalization
//!
//! Strictly separated from static [`crate::StructuralResultBundle`] results so modal
//! eigenproperties and transient time-history responses are never conflated with static
//! equilibrium or linear load combinations.

use crate::results::StructuralResultSource;
use cemp_units::{
    AccelerationMps2, AngleRad, AngularFrequencyRadS, EngineeringTable, EngineeringUnit,
    FrequencyHz, LengthMeter, MassKg, QuantityValue, SourceCoordinate, TableCell, TableCellValue,
    TableColumn, TableDataType, TableDefinition, TableDiagnostic, TableProvenance, TableRow, TimeS,
    VelocityMps,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use thiserror::Error;

pub const STRUCTURAL_DYNAMIC_RESULTS_SCHEMA_VERSION: &str = "cemp.structural.dynamic_results.v1";
pub const STRUCTURAL_DYNAMIC_RESULT_BUNDLE_SCHEMA_VERSION: &str =
    "cemp.structural.dynamic_result_bundle.v1";

/// Classification of normalized dynamic solver output sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DynamicAnalysisKind {
    Modal,
    TimeHistory,
}

/// Validation errors for dynamic structural analysis result bundles.
#[derive(Error, Debug, PartialEq, Clone, Serialize, Deserialize, JsonSchema)]
pub enum DynamicResultValidationError {
    #[error("Missing or empty metadata field '{field}'")]
    MissingMetadata { field: &'static str },

    #[error("Non-finite floating-point value in {entity} ({key}) field '{field}'")]
    NonFiniteValue {
        entity: &'static str,
        key: String,
        field: &'static str,
    },

    #[error("Duplicate dynamic result key '{key}' in {entity}")]
    DuplicateKey { entity: &'static str, key: String },

    #[error("Invalid dynamic physical value in {entity} ({key}): {reason}")]
    PhysicalInconsistency {
        entity: &'static str,
        key: String,
        reason: String,
    },

    #[error("Empty dynamic result set: neither modal nor time-history results present")]
    EmptyResultSet,

    #[error("Unit conversion error in {entity} ({key}) field '{field}': {reason}")]
    UnitConversion {
        entity: &'static str,
        key: String,
        field: &'static str,
        reason: String,
    },

    #[error("Dynamic EngineeringTable validation failed for '{table_id}': {diagnostics:?}")]
    TableValidationFailed {
        table_id: String,
        diagnostics: Vec<String>,
    },
}

/// Single natural mode eigenfrequency, period, and modal participating mass ratios.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralModalModeResult {
    pub modal_setting_id: u32,
    pub mode_number: u32,
    pub frequency: FrequencyHz,
    pub period: TimeS,
    pub angular_frequency: AngularFrequencyRadS,
    pub effective_mass_factor_x: f64,
    pub effective_mass_factor_y: f64,
    pub effective_mass_factor_z: f64,
    pub cumulative_mass_factor_x: f64,
    pub cumulative_mass_factor_y: f64,
    pub cumulative_mass_factor_z: f64,
}

/// Single nodal eigenvector / normalized mode shape entry for a natural mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralModalModeShapeNode {
    pub mode_number: u32,
    pub node_id: u32,
    pub u_x: LengthMeter,
    pub u_y: LengthMeter,
    pub u_z: LengthMeter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phi_x: Option<AngleRad>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phi_y: Option<AngleRad>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phi_z: Option<AngleRad>,
}

/// Complete modal eigensolution for one [`crate::StructuralModalAnalysisSettings`] run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralModalResultSet {
    pub modal_setting_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_participating_mass_x: Option<MassKg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_participating_mass_y: Option<MassKg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_participating_mass_z: Option<MassKg>,
    pub modes: Vec<StructuralModalModeResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mode_shapes: Vec<StructuralModalModeShapeNode>,
}

/// Envelope peak transient nodal response from a dynamic time-history analysis case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TimeHistoryPeakResponse {
    pub time_history_case_id: u32,
    pub node_id: u32,
    pub peak_time_u_x: TimeS,
    pub peak_time_u_y: TimeS,
    pub peak_time_u_z: TimeS,
    pub max_abs_displacement_x: LengthMeter,
    pub max_abs_displacement_y: LengthMeter,
    pub max_abs_displacement_z: LengthMeter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_velocity_x: Option<VelocityMps>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_velocity_y: Option<VelocityMps>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_velocity_z: Option<VelocityMps>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_acceleration_x: Option<AccelerationMps2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_acceleration_y: Option<AccelerationMps2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_acceleration_z: Option<AccelerationMps2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_displacement_x: Option<LengthMeter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_displacement_x: Option<LengthMeter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_displacement_y: Option<LengthMeter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_displacement_y: Option<LengthMeter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_displacement_z: Option<LengthMeter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_displacement_z: Option<LengthMeter>,
}

/// One sampled time-history step point for a node in SI units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TimeHistoryStepPoint {
    pub time: TimeS,
    pub displacement_x: LengthMeter,
    pub displacement_y: LengthMeter,
    pub displacement_z: LengthMeter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceleration_x: Option<AccelerationMps2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceleration_y: Option<AccelerationMps2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceleration_z: Option<AccelerationMps2>,
}

/// Complete step-by-step transient response time series for one `(case, node)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TimeHistoryStepSeries {
    pub time_history_case_id: u32,
    pub node_id: u32,
    pub points: Vec<TimeHistoryStepPoint>,
}

/// Dynamic response outputs extracted from one [`crate::StructuralTimeHistoryCase`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralTimeHistoryResultSet {
    pub time_history_case_id: u32,
    pub nodal_peaks: Vec<TimeHistoryPeakResponse>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub step_series: Vec<TimeHistoryStepSeries>,
}

/// Top-level normalized dynamic result payload strictly typed in SI units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralDynamicResultSet {
    pub schema_version: String,
    pub source: StructuralResultSource,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modal_results: Vec<StructuralModalResultSet>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub time_history_results: Vec<StructuralTimeHistoryResultSet>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Deterministic dynamic result summary statistics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralDynamicResultSummary {
    pub modal_set_count: usize,
    pub total_mode_count: usize,
    pub time_history_set_count: usize,
    pub total_peak_row_count: usize,
    pub total_step_series_count: usize,
    pub warning_count: usize,
}

/// Typed `EngineeringTable` projections generated from validated SI dynamic results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DynamicEngineeringTables {
    pub modal_modes: EngineeringTable,
    pub time_history_peaks: EngineeringTable,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_shapes: Option<EngineeringTable>,
}

/// Auditable dynamic result artifact bundle separate from static result bundles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralDynamicResultBundle {
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_sha256: Option<String>,
    pub dynamic_kind: Vec<DynamicAnalysisKind>,
    pub result_set: StructuralDynamicResultSet,
    pub summary: StructuralDynamicResultSummary,
    pub tables: DynamicEngineeringTables,
    pub canonical_sha256: String,
}

impl StructuralDynamicResultSet {
    pub fn summary(&self) -> StructuralDynamicResultSummary {
        StructuralDynamicResultSummary {
            modal_set_count: self.modal_results.len(),
            total_mode_count: self.modal_results.iter().map(|m| m.modes.len()).sum(),
            time_history_set_count: self.time_history_results.len(),
            total_peak_row_count: self
                .time_history_results
                .iter()
                .map(|t| t.nodal_peaks.len())
                .sum(),
            total_step_series_count: self
                .time_history_results
                .iter()
                .map(|t| t.step_series.len())
                .sum(),
            warning_count: self.warnings.len(),
        }
    }

    pub fn validate(&self) -> Result<(), DynamicResultValidationError> {
        if self.schema_version.trim().is_empty() {
            return Err(DynamicResultValidationError::MissingMetadata {
                field: "schema_version",
            });
        }
        if self.source.application.trim().is_empty() {
            return Err(DynamicResultValidationError::MissingMetadata {
                field: "source.application",
            });
        }
        if self.source.model_name.trim().is_empty() {
            return Err(DynamicResultValidationError::MissingMetadata {
                field: "source.model_name",
            });
        }
        if self.modal_results.is_empty() && self.time_history_results.is_empty() {
            return Err(DynamicResultValidationError::EmptyResultSet);
        }

        let mut modal_set_ids = BTreeSet::new();
        for mset in &self.modal_results {
            if !modal_set_ids.insert(mset.modal_setting_id) {
                return Err(DynamicResultValidationError::DuplicateKey {
                    entity: "modal_result_set",
                    key: mset.modal_setting_id.to_string(),
                });
            }
            if mset.modes.is_empty() {
                return Err(DynamicResultValidationError::PhysicalInconsistency {
                    entity: "modal_result_set",
                    key: mset.modal_setting_id.to_string(),
                    reason: "Modal result set contains zero modes".to_string(),
                });
            }
            for (opt_m, field) in [
                (
                    mset.total_participating_mass_x,
                    "total_participating_mass_x",
                ),
                (
                    mset.total_participating_mass_y,
                    "total_participating_mass_y",
                ),
                (
                    mset.total_participating_mass_z,
                    "total_participating_mass_z",
                ),
            ] {
                if let Some(m) = opt_m {
                    if !m.is_finite() || m.value() < 0.0 {
                        return Err(DynamicResultValidationError::PhysicalInconsistency {
                            entity: "modal_result_set",
                            key: mset.modal_setting_id.to_string(),
                            reason: format!("{field} must be finite and non-negative"),
                        });
                    }
                }
            }

            let mut mode_keys = BTreeSet::new();
            let mut prev_cum = [0.0_f64; 3];
            for mode in &mset.modes {
                let key = format!("{}:mode:{}", mode.modal_setting_id, mode.mode_number);
                if mode.modal_setting_id != mset.modal_setting_id {
                    return Err(DynamicResultValidationError::PhysicalInconsistency {
                        entity: "modal_mode",
                        key,
                        reason: format!(
                            "Mode belongs to modal_setting_id {}, expected {}",
                            mode.modal_setting_id, mset.modal_setting_id
                        ),
                    });
                }
                if mode.mode_number == 0 {
                    return Err(DynamicResultValidationError::PhysicalInconsistency {
                        entity: "modal_mode",
                        key,
                        reason: "mode_number must be >= 1".to_string(),
                    });
                }
                if !mode_keys.insert(mode.mode_number) {
                    return Err(DynamicResultValidationError::DuplicateKey {
                        entity: "modal_mode",
                        key,
                    });
                }
                for (val, field) in [
                    (mode.frequency.value(), "frequency"),
                    (mode.period.value(), "period"),
                    (mode.angular_frequency.value(), "angular_frequency"),
                ] {
                    if !val.is_finite() {
                        return Err(DynamicResultValidationError::NonFiniteValue {
                            entity: "modal_mode",
                            key,
                            field,
                        });
                    }
                    if val <= 0.0 {
                        return Err(DynamicResultValidationError::PhysicalInconsistency {
                            entity: "modal_mode",
                            key,
                            reason: format!("{field} must be strictly positive, got {val}"),
                        });
                    }
                }
                let prod_err = (mode.frequency.value() * mode.period.value() - 1.0).abs();
                if prod_err > 1.0e-3 {
                    return Err(DynamicResultValidationError::PhysicalInconsistency {
                        entity: "modal_mode",
                        key,
                        reason: format!(
                            "Frequency f={} Hz and period T={} s violate f*T=1 (err={prod_err:.3e})",
                            mode.frequency.value(),
                            mode.period.value()
                        ),
                    });
                }
                let expected_omega = 2.0 * std::f64::consts::PI * mode.frequency.value();
                let omega_rel_err =
                    (mode.angular_frequency.value() - expected_omega).abs() / expected_omega;
                if omega_rel_err > 1.0e-3 {
                    return Err(DynamicResultValidationError::PhysicalInconsistency {
                        entity: "modal_mode",
                        key,
                        reason: format!(
                            "Angular frequency {} rad/s diverges from 2πf={expected_omega:.4} rad/s",
                            mode.angular_frequency.value()
                        ),
                    });
                }

                let eff = [
                    (mode.effective_mass_factor_x, "effective_mass_factor_x"),
                    (mode.effective_mass_factor_y, "effective_mass_factor_y"),
                    (mode.effective_mass_factor_z, "effective_mass_factor_z"),
                ];
                let cum = [
                    (mode.cumulative_mass_factor_x, "cumulative_mass_factor_x"),
                    (mode.cumulative_mass_factor_y, "cumulative_mass_factor_y"),
                    (mode.cumulative_mass_factor_z, "cumulative_mass_factor_z"),
                ];
                for axis in 0..3 {
                    let (ev, ef) = eff[axis];
                    let (cv, cf) = cum[axis];
                    if !ev.is_finite() {
                        return Err(DynamicResultValidationError::NonFiniteValue {
                            entity: "modal_mode",
                            key,
                            field: ef,
                        });
                    }
                    if !cv.is_finite() {
                        return Err(DynamicResultValidationError::NonFiniteValue {
                            entity: "modal_mode",
                            key,
                            field: cf,
                        });
                    }
                    if !(0.0..=1.0001).contains(&ev) || !(0.0..=1.0001).contains(&cv) {
                        return Err(DynamicResultValidationError::PhysicalInconsistency {
                            entity: "modal_mode",
                            key,
                            reason: format!(
                                "Modal mass factor outside [0, 1] (eff={ev}, cum={cv})"
                            ),
                        });
                    }
                    if cv + 1.0e-6 < prev_cum[axis] {
                        return Err(DynamicResultValidationError::PhysicalInconsistency {
                            entity: "modal_mode",
                            key,
                            reason: format!(
                                "Cumulative modal mass decreased ({cv} < {})",
                                prev_cum[axis]
                            ),
                        });
                    }
                    prev_cum[axis] = cv;
                }
            }

            let mut shape_keys = BTreeSet::new();
            for ms in &mset.mode_shapes {
                let key = format!(
                    "{}:mode{}:node{}",
                    mset.modal_setting_id, ms.mode_number, ms.node_id
                );
                if ms.mode_number == 0 || ms.node_id == 0 {
                    return Err(DynamicResultValidationError::PhysicalInconsistency {
                        entity: "modal_mode_shape",
                        key,
                        reason: "mode_number and node_id must be >= 1".to_string(),
                    });
                }
                if !mode_keys.contains(&ms.mode_number) {
                    return Err(DynamicResultValidationError::PhysicalInconsistency {
                        entity: "modal_mode_shape",
                        key,
                        reason: format!(
                            "Mode shape references mode_number {} not present in modal_modes",
                            ms.mode_number
                        ),
                    });
                }
                if !shape_keys.insert((ms.mode_number, ms.node_id)) {
                    return Err(DynamicResultValidationError::DuplicateKey {
                        entity: "modal_mode_shape",
                        key,
                    });
                }
                for (val, field) in [
                    (ms.u_x.value(), "u_x"),
                    (ms.u_y.value(), "u_y"),
                    (ms.u_z.value(), "u_z"),
                ] {
                    if !val.is_finite() {
                        return Err(DynamicResultValidationError::NonFiniteValue {
                            entity: "modal_mode_shape",
                            key,
                            field,
                        });
                    }
                }
                for (opt, field) in [
                    (ms.phi_x.map(|a| a.value()), "phi_x"),
                    (ms.phi_y.map(|a| a.value()), "phi_y"),
                    (ms.phi_z.map(|a| a.value()), "phi_z"),
                ] {
                    if let Some(v) = opt {
                        if !v.is_finite() {
                            return Err(DynamicResultValidationError::NonFiniteValue {
                                entity: "modal_mode_shape",
                                key,
                                field,
                            });
                        }
                    }
                }
            }
        }

        let mut th_set_ids = BTreeSet::new();
        for th in &self.time_history_results {
            if !th_set_ids.insert(th.time_history_case_id) {
                return Err(DynamicResultValidationError::DuplicateKey {
                    entity: "time_history_result_set",
                    key: th.time_history_case_id.to_string(),
                });
            }
            if th.nodal_peaks.is_empty() && th.step_series.is_empty() {
                return Err(DynamicResultValidationError::PhysicalInconsistency {
                    entity: "time_history_result_set",
                    key: th.time_history_case_id.to_string(),
                    reason: "Time-history result set has no nodal peaks or step series".to_string(),
                });
            }

            let mut peak_nodes = BTreeSet::new();
            for peak in &th.nodal_peaks {
                let key = format!("{}:node:{}", peak.time_history_case_id, peak.node_id);
                if peak.time_history_case_id != th.time_history_case_id {
                    return Err(DynamicResultValidationError::PhysicalInconsistency {
                        entity: "time_history_peak",
                        key,
                        reason: format!(
                            "Peak row case_id {} does not match parent {}",
                            peak.time_history_case_id, th.time_history_case_id
                        ),
                    });
                }
                if !peak_nodes.insert(peak.node_id) {
                    return Err(DynamicResultValidationError::DuplicateKey {
                        entity: "time_history_peak",
                        key,
                    });
                }
                for (val, field, non_neg) in [
                    (peak.peak_time_u_x.value(), "peak_time_u_x", true),
                    (peak.peak_time_u_y.value(), "peak_time_u_y", true),
                    (peak.peak_time_u_z.value(), "peak_time_u_z", true),
                    (
                        peak.max_abs_displacement_x.value(),
                        "max_abs_displacement_x",
                        true,
                    ),
                    (
                        peak.max_abs_displacement_y.value(),
                        "max_abs_displacement_y",
                        true,
                    ),
                    (
                        peak.max_abs_displacement_z.value(),
                        "max_abs_displacement_z",
                        true,
                    ),
                ] {
                    if !val.is_finite() {
                        return Err(DynamicResultValidationError::NonFiniteValue {
                            entity: "time_history_peak",
                            key,
                            field,
                        });
                    }
                    if non_neg && val < 0.0 {
                        return Err(DynamicResultValidationError::PhysicalInconsistency {
                            entity: "time_history_peak",
                            key,
                            reason: format!("{field} cannot be negative ({val})"),
                        });
                    }
                }
                for (opt, field) in [
                    (
                        peak.max_abs_velocity_x.map(|v| v.value()),
                        "max_abs_velocity_x",
                    ),
                    (
                        peak.max_abs_velocity_y.map(|v| v.value()),
                        "max_abs_velocity_y",
                    ),
                    (
                        peak.max_abs_velocity_z.map(|v| v.value()),
                        "max_abs_velocity_z",
                    ),
                    (
                        peak.max_abs_acceleration_x.map(|a| a.value()),
                        "max_abs_acceleration_x",
                    ),
                    (
                        peak.max_abs_acceleration_y.map(|a| a.value()),
                        "max_abs_acceleration_y",
                    ),
                    (
                        peak.max_abs_acceleration_z.map(|a| a.value()),
                        "max_abs_acceleration_z",
                    ),
                ] {
                    if let Some(v) = opt {
                        if !v.is_finite() {
                            return Err(DynamicResultValidationError::NonFiniteValue {
                                entity: "time_history_peak",
                                key,
                                field,
                            });
                        }
                        if v < 0.0 {
                            return Err(DynamicResultValidationError::PhysicalInconsistency {
                                entity: "time_history_peak",
                                key,
                                reason: format!("{field} cannot be negative ({v})"),
                            });
                        }
                    }
                }
                for (min_d, max_d, axis) in [
                    (peak.min_displacement_x, peak.max_displacement_x, "X"),
                    (peak.min_displacement_y, peak.max_displacement_y, "Y"),
                    (peak.min_displacement_z, peak.max_displacement_z, "Z"),
                ] {
                    if let (Some(lo), Some(hi)) = (min_d, max_d) {
                        if !lo.is_finite() || !hi.is_finite() {
                            return Err(DynamicResultValidationError::NonFiniteValue {
                                entity: "time_history_peak",
                                key,
                                field: "min_max_displacement",
                            });
                        }
                        if lo.value() > hi.value() {
                            return Err(DynamicResultValidationError::PhysicalInconsistency {
                                entity: "time_history_peak",
                                key,
                                reason: format!(
                                    "{axis} min_displacement {} > max_displacement {}",
                                    lo.value(),
                                    hi.value()
                                ),
                            });
                        }
                    }
                }
            }

            let mut series_nodes = BTreeSet::new();
            for series in &th.step_series {
                let key = format!(
                    "{}:series_node:{}",
                    series.time_history_case_id, series.node_id
                );
                if series.time_history_case_id != th.time_history_case_id {
                    return Err(DynamicResultValidationError::PhysicalInconsistency {
                        entity: "time_history_step_series",
                        key,
                        reason: "Step series case_id mismatches parent".to_string(),
                    });
                }
                if !series_nodes.insert(series.node_id) {
                    return Err(DynamicResultValidationError::DuplicateKey {
                        entity: "time_history_step_series",
                        key,
                    });
                }
                if series.points.len() < 2 {
                    return Err(DynamicResultValidationError::PhysicalInconsistency {
                        entity: "time_history_step_series",
                        key,
                        reason: "Step series must contain at least 2 time steps".to_string(),
                    });
                }
                let mut prev_t: Option<f64> = None;
                for pt in &series.points {
                    for (val, field) in [
                        (pt.time.value(), "time"),
                        (pt.displacement_x.value(), "displacement_x"),
                        (pt.displacement_y.value(), "displacement_y"),
                        (pt.displacement_z.value(), "displacement_z"),
                    ] {
                        if !val.is_finite() {
                            return Err(DynamicResultValidationError::NonFiniteValue {
                                entity: "time_history_step_point",
                                key,
                                field,
                            });
                        }
                    }
                    if pt.time.value() < 0.0 {
                        return Err(DynamicResultValidationError::PhysicalInconsistency {
                            entity: "time_history_step_point",
                            key,
                            reason: "Negative time in step series".to_string(),
                        });
                    }
                    if let Some(prev) = prev_t {
                        if pt.time.value() <= prev {
                            return Err(DynamicResultValidationError::PhysicalInconsistency {
                                entity: "time_history_step_point",
                                key,
                                reason: format!(
                                    "Non-increasing time step ({} <= {prev})",
                                    pt.time.value()
                                ),
                            });
                        }
                    }
                    prev_t = Some(pt.time.value());
                }
            }
        }

        Ok(())
    }

    pub fn to_engineering_tables(
        &self,
        project_id: Option<String>,
        project_revision: Option<u64>,
    ) -> Result<DynamicEngineeringTables, DynamicResultValidationError> {
        let provenance = project_id.map(|pid| TableProvenance {
            project_id: Some(pid),
            project_revision,
        });
        let mut modal_table = EngineeringTable::new(TableDefinition {
            id: "structural.dynamic.modal_modes".to_string(),
            name: "Modal Natural Frequencies & Mass Participation".to_string(),
            worksheet: "ModalModes".to_string(),
            columns: vec![
                col(
                    "modal_setting_id",
                    "Modal Setting ID",
                    TableDataType::Integer,
                    true,
                ),
                col("mode_number", "Mode", TableDataType::Integer, true),
                col(
                    "frequency",
                    "Frequency",
                    TableDataType::Quantity(EngineeringUnit::Hz),
                    true,
                ),
                col(
                    "period",
                    "Period",
                    TableDataType::Quantity(EngineeringUnit::S),
                    true,
                ),
                col(
                    "angular_frequency",
                    "Omega",
                    TableDataType::Quantity(EngineeringUnit::RadPerS),
                    true,
                ),
                col(
                    "effective_mass_factor_x",
                    "Meff X Ratio",
                    TableDataType::Number,
                    true,
                ),
                col(
                    "effective_mass_factor_y",
                    "Meff Y Ratio",
                    TableDataType::Number,
                    true,
                ),
                col(
                    "effective_mass_factor_z",
                    "Meff Z Ratio",
                    TableDataType::Number,
                    true,
                ),
            ],
            provenance: provenance.clone(),
        });

        let mut modal_row_idx = 0usize;
        for mset in &self.modal_results {
            for mode in &mset.modes {
                modal_row_idx += 1;
                let key = format!("{}:{}", mode.modal_setting_id, mode.mode_number);
                let src = |col_idx: usize| {
                    Some(SourceCoordinate {
                        worksheet: "ModalModes".to_string(),
                        row: modal_row_idx + 1,
                        column: col_idx,
                    })
                };
                modal_table.add_row(TableRow {
                    id: key.clone(),
                    cells: vec![
                        int_cell(i64::from(mode.modal_setting_id), src(1)),
                        int_cell(i64::from(mode.mode_number), src(2)),
                        qty_cell(
                            "modal_mode",
                            &key,
                            "frequency",
                            mode.frequency.value(),
                            EngineeringUnit::Hz,
                            src(3),
                        )?,
                        qty_cell(
                            "modal_mode",
                            &key,
                            "period",
                            mode.period.value(),
                            EngineeringUnit::S,
                            src(4),
                        )?,
                        qty_cell(
                            "modal_mode",
                            &key,
                            "angular_frequency",
                            mode.angular_frequency.value(),
                            EngineeringUnit::RadPerS,
                            src(5),
                        )?,
                        num_cell(mode.effective_mass_factor_x, src(6)),
                        num_cell(mode.effective_mass_factor_y, src(7)),
                        num_cell(mode.effective_mass_factor_z, src(8)),
                    ],
                });
            }
        }
        validate_table(&modal_table)?;

        let mut peak_table = EngineeringTable::new(TableDefinition {
            id: "structural.dynamic.time_history_peaks".to_string(),
            name: "Time-History Peak Nodal Responses".to_string(),
            worksheet: "TimeHistoryPeaks".to_string(),
            columns: vec![
                col(
                    "time_history_case_id",
                    "TH Case ID",
                    TableDataType::Integer,
                    true,
                ),
                col("node_id", "Node ID", TableDataType::Integer, true),
                col(
                    "max_abs_u_x",
                    "Max |ux|",
                    TableDataType::Quantity(EngineeringUnit::M),
                    true,
                ),
                col(
                    "max_abs_u_y",
                    "Max |uy|",
                    TableDataType::Quantity(EngineeringUnit::M),
                    true,
                ),
                col(
                    "max_abs_u_z",
                    "Max |uz|",
                    TableDataType::Quantity(EngineeringUnit::M),
                    true,
                ),
                col(
                    "peak_time_u_x",
                    "t_peak_x",
                    TableDataType::Quantity(EngineeringUnit::S),
                    true,
                ),
                col(
                    "peak_time_u_y",
                    "t_peak_y",
                    TableDataType::Quantity(EngineeringUnit::S),
                    true,
                ),
                col(
                    "peak_time_u_z",
                    "t_peak_z",
                    TableDataType::Quantity(EngineeringUnit::S),
                    true,
                ),
            ],
            provenance,
        });

        let mut peak_row_idx = 0usize;
        for th in &self.time_history_results {
            for peak in &th.nodal_peaks {
                peak_row_idx += 1;
                let key = format!("{}:{}", peak.time_history_case_id, peak.node_id);
                let src = |col_idx: usize| {
                    Some(SourceCoordinate {
                        worksheet: "TimeHistoryPeaks".to_string(),
                        row: peak_row_idx + 1,
                        column: col_idx,
                    })
                };
                peak_table.add_row(TableRow {
                    id: key.clone(),
                    cells: vec![
                        int_cell(i64::from(peak.time_history_case_id), src(1)),
                        int_cell(i64::from(peak.node_id), src(2)),
                        qty_cell(
                            "time_history_peak",
                            &key,
                            "max_abs_u_x",
                            peak.max_abs_displacement_x.value(),
                            EngineeringUnit::M,
                            src(3),
                        )?,
                        qty_cell(
                            "time_history_peak",
                            &key,
                            "max_abs_u_y",
                            peak.max_abs_displacement_y.value(),
                            EngineeringUnit::M,
                            src(4),
                        )?,
                        qty_cell(
                            "time_history_peak",
                            &key,
                            "max_abs_u_z",
                            peak.max_abs_displacement_z.value(),
                            EngineeringUnit::M,
                            src(5),
                        )?,
                        qty_cell(
                            "time_history_peak",
                            &key,
                            "peak_time_u_x",
                            peak.peak_time_u_x.value(),
                            EngineeringUnit::S,
                            src(6),
                        )?,
                        qty_cell(
                            "time_history_peak",
                            &key,
                            "peak_time_u_y",
                            peak.peak_time_u_y.value(),
                            EngineeringUnit::S,
                            src(7),
                        )?,
                        qty_cell(
                            "time_history_peak",
                            &key,
                            "peak_time_u_z",
                            peak.peak_time_u_z.value(),
                            EngineeringUnit::S,
                            src(8),
                        )?,
                    ],
                });
            }
        }
        validate_table(&peak_table)?;

        let has_mode_shapes = self.modal_results.iter().any(|m| !m.mode_shapes.is_empty());
        let mode_shapes_table = if has_mode_shapes {
            let mut tbl = EngineeringTable::new(TableDefinition {
                id: "structural.dynamic.mode_shapes".to_string(),
                name: "Modal Nodal Mode Shapes".to_string(),
                worksheet: "ModeShapes".to_string(),
                columns: vec![
                    col(
                        "modal_setting_id",
                        "Modal Setting ID",
                        TableDataType::Integer,
                        true,
                    ),
                    col("mode_number", "Mode", TableDataType::Integer, true),
                    col("node_id", "Node ID", TableDataType::Integer, true),
                    col(
                        "u_x",
                        "u_x",
                        TableDataType::Quantity(EngineeringUnit::M),
                        true,
                    ),
                    col(
                        "u_y",
                        "u_y",
                        TableDataType::Quantity(EngineeringUnit::M),
                        true,
                    ),
                    col(
                        "u_z",
                        "u_z",
                        TableDataType::Quantity(EngineeringUnit::M),
                        true,
                    ),
                ],
                provenance: peak_table.definition.provenance.clone(),
            });
            let mut row_idx = 0usize;
            for mset in &self.modal_results {
                for ms in &mset.mode_shapes {
                    row_idx += 1;
                    let key = format!(
                        "{}:{}:{}",
                        mset.modal_setting_id, ms.mode_number, ms.node_id
                    );
                    let src = |col_idx: usize| {
                        Some(SourceCoordinate {
                            worksheet: "ModeShapes".to_string(),
                            row: row_idx + 1,
                            column: col_idx,
                        })
                    };
                    tbl.add_row(TableRow {
                        id: key.clone(),
                        cells: vec![
                            int_cell(i64::from(mset.modal_setting_id), src(1)),
                            int_cell(i64::from(ms.mode_number), src(2)),
                            int_cell(i64::from(ms.node_id), src(3)),
                            qty_cell(
                                "modal_mode_shape",
                                &key,
                                "u_x",
                                ms.u_x.value(),
                                EngineeringUnit::M,
                                src(4),
                            )?,
                            qty_cell(
                                "modal_mode_shape",
                                &key,
                                "u_y",
                                ms.u_y.value(),
                                EngineeringUnit::M,
                                src(5),
                            )?,
                            qty_cell(
                                "modal_mode_shape",
                                &key,
                                "u_z",
                                ms.u_z.value(),
                                EngineeringUnit::M,
                                src(6),
                            )?,
                        ],
                    });
                }
            }
            validate_table(&tbl)?;
            Some(tbl)
        } else {
            None
        };

        Ok(DynamicEngineeringTables {
            modal_modes: modal_table,
            time_history_peaks: peak_table,
            mode_shapes: mode_shapes_table,
        })
    }
}

impl StructuralDynamicResultBundle {
    /// Builds and validates a canonical dynamic result bundle with explicit SI tables and SHA-256.
    pub fn build_si(
        result_set: StructuralDynamicResultSet,
        project_id: Option<String>,
        project_revision: Option<u64>,
        model_sha256: Option<String>,
    ) -> Result<Self, DynamicResultValidationError> {
        result_set.validate()?;
        let summary = result_set.summary();
        let tables = result_set.to_engineering_tables(project_id.clone(), project_revision)?;

        let mut dynamic_kind = Vec::new();
        if !result_set.modal_results.is_empty() {
            dynamic_kind.push(DynamicAnalysisKind::Modal);
        }
        if !result_set.time_history_results.is_empty() {
            dynamic_kind.push(DynamicAnalysisKind::TimeHistory);
        }

        let mut bundle = Self {
            schema_version: STRUCTURAL_DYNAMIC_RESULT_BUNDLE_SCHEMA_VERSION.to_string(),
            project_id,
            project_revision,
            model_sha256,
            dynamic_kind,
            result_set,
            summary,
            tables,
            canonical_sha256: String::new(),
        };
        bundle.canonical_sha256 = bundle.compute_canonical_sha256()?;
        Ok(bundle)
    }

    pub fn compute_canonical_sha256(&self) -> Result<String, DynamicResultValidationError> {
        let mut normalized = self.clone();
        normalized.canonical_sha256.clear();
        // Normalize once through JSON round-trip so floats/optional metadata hash
        // identically in memory and after disk deserialization.
        let initial_bytes = serde_json::to_vec(&normalized).map_err(|e| {
            DynamicResultValidationError::UnitConversion {
                entity: "dynamic_result_bundle",
                key: "canonical_sha256".to_string(),
                field: "json",
                reason: e.to_string(),
            }
        })?;
        let roundtrip: Self = serde_json::from_slice(&initial_bytes).map_err(|e| {
            DynamicResultValidationError::UnitConversion {
                entity: "dynamic_result_bundle",
                key: "canonical_sha256".to_string(),
                field: "json",
                reason: e.to_string(),
            }
        })?;
        let bytes = serde_json::to_vec(&roundtrip).map_err(|e| {
            DynamicResultValidationError::UnitConversion {
                entity: "dynamic_result_bundle",
                key: "canonical_sha256".to_string(),
                field: "json",
                reason: e.to_string(),
            }
        })?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        Ok(hex::encode(hasher.finalize()))
    }
}

fn col(id: &str, name: &str, data_type: TableDataType, required: bool) -> TableColumn {
    TableColumn {
        id: id.to_string(),
        name: name.to_string(),
        data_type,
        required,
    }
}

fn int_cell(val: i64, source: Option<SourceCoordinate>) -> TableCell {
    TableCell {
        value: TableCellValue::Integer(val),
        source,
    }
}

fn num_cell(val: f64, source: Option<SourceCoordinate>) -> TableCell {
    TableCell {
        value: TableCellValue::Number(val),
        source,
    }
}

fn qty_cell(
    entity: &'static str,
    key: &str,
    field: &'static str,
    val: f64,
    unit: EngineeringUnit,
    source: Option<SourceCoordinate>,
) -> Result<TableCell, DynamicResultValidationError> {
    let q = QuantityValue::new(val, unit).map_err(|e| {
        DynamicResultValidationError::UnitConversion {
            entity,
            key: key.to_string(),
            field,
            reason: e.to_string(),
        }
    })?;
    Ok(TableCell {
        value: TableCellValue::Quantity(q),
        source,
    })
}

fn validate_table(table: &EngineeringTable) -> Result<(), DynamicResultValidationError> {
    let diags: Vec<TableDiagnostic> = table.validate();
    if !diags.is_empty() {
        return Err(DynamicResultValidationError::TableValidationFailed {
            table_id: table.definition.id.clone(),
            diagnostics: diags
                .into_iter()
                .map(|d| format!("{:?}: {}", d.code, d.message))
                .collect(),
        });
    }
    Ok(())
}
