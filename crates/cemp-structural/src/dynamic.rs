//! # Vendor-Neutral Dynamic Structural Analysis Schemas
//!
//! Typed domain models for modal eigenanalysis, lumped/consistent nodal masses,
//! load-to-mass conversions, modal/Rayleigh/per-mode damping, ground-motion
//! accelerograms (`AccelerationTimeHistory`), and direct/modal time-history
//! integration settings & excitation cases.

use crate::verification::InputProvenanceStatus;
use crate::{StructuralLoadCase, StructuralNode, StructuralValidationError};
use cemp_units::{
    AccelerationMps2, DampingRatio, FiniteFactor, FrequencyHz, MassKg, NonNegativeFactor,
    RayleighMassCoeffPerS, RayleighStiffnessCoeffS, RotationalInertiaKgM2, TimeS,
    STANDARD_GRAVITY_M_S2,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Explicit nodal concentrated mass and optional rotational inertia for dynamic analyses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralNodalMass {
    pub id: u32,
    pub name: String,
    pub node_id: u32,
    pub mass_x: MassKg,
    pub mass_y: MassKg,
    pub mass_z: MassKg,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::typed_serde::de_opt_quantity_or_f64"
    )]
    pub inertia_xx_kg_m2: Option<RotationalInertiaKgM2>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::typed_serde::de_opt_quantity_or_f64"
    )]
    pub inertia_yy_kg_m2: Option<RotationalInertiaKgM2>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::typed_serde::de_opt_quantity_or_f64"
    )]
    pub inertia_zz_kg_m2: Option<RotationalInertiaKgM2>,
    pub provenance: InputProvenanceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Rule converting static gravity/superimposed load cases into dynamic seismic mass.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LoadToMassConversion {
    pub id: u32,
    pub name: String,
    pub load_case_id: u32,
    /// Non-negative dimensionless combination multiplier (e.g. `1.0` for dead load, `0.3` for imposed load).
    pub factor: NonNegativeFactor,
    /// Active mass conversion axes `[X, Y, Z]`.
    pub mass_directions: [bool; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Damping constitutive formulation for modal and time-history analyses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "model_kind")]
pub enum DampingModel {
    /// Uniform viscous damping ratio ζ applied to every mode (e.g. `0.02` = 2%).
    ConstantModalDamping { damping_ratio: DampingRatio },
    /// Rayleigh proportional damping `C = alpha * M + beta * K`.
    RayleighDamping {
        #[serde(deserialize_with = "crate::typed_serde::de_quantity_or_f64")]
        alpha_mass_coeff: RayleighMassCoeffPerS,
        #[serde(deserialize_with = "crate::typed_serde::de_quantity_or_f64")]
        beta_stiffness_coeff: RayleighStiffnessCoeffS,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reference_frequencies_hz: Option<[FrequencyHz; 2]>,
    },
    /// Mode-by-mode damping ratio map (`1`-based mode number -> ζ_i).
    PerModeDamping {
        mode_damping_ratios: BTreeMap<u32, DampingRatio>,
        default_ratio: DampingRatio,
    },
}

impl DampingModel {
    /// Evaluates the Rayleigh effective damping ratio `ζ(f) = alpha / (2 ω) + (beta * ω) / 2`
    /// where `ω = 2π f`. Returns `None` for non-Rayleigh models or non-positive frequencies.
    pub fn rayleigh_ratio_at(&self, freq: FrequencyHz) -> Option<f64> {
        let Self::RayleighDamping {
            alpha_mass_coeff,
            beta_stiffness_coeff,
            ..
        } = self
        else {
            return None;
        };
        if !freq.is_finite() || freq.value() <= 0.0 {
            return None;
        }
        let omega = 2.0 * std::f64::consts::PI * freq.value();
        Some(alpha_mass_coeff.value() / (2.0 * omega) + 0.5 * beta_stiffness_coeff.value() * omega)
    }

    pub fn validate(&self, id: u32) -> Result<(), StructuralValidationError> {
        let check_zeta =
            |z: DampingRatio, field: &'static str| -> Result<(), StructuralValidationError> {
                let zv = z.value();
                if !zv.is_finite() {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "damping_definition",
                        id,
                        field,
                    });
                }
                if !(0.0..1.0).contains(&zv) {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "damping_definition",
                        id,
                        reason: format!("Damping ratio {field}={zv} must lie within [0.0, 1.0)"),
                    });
                }
                Ok(())
            };

        match self {
            Self::ConstantModalDamping { damping_ratio } => {
                check_zeta(*damping_ratio, "damping_ratio")
            }
            Self::RayleighDamping {
                alpha_mass_coeff,
                beta_stiffness_coeff,
                reference_frequencies_hz,
            } => {
                let a = alpha_mass_coeff.value();
                let b = beta_stiffness_coeff.value();
                if !a.is_finite() {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "damping_definition",
                        id,
                        field: "alpha_mass_coeff",
                    });
                }
                if !b.is_finite() {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "damping_definition",
                        id,
                        field: "beta_stiffness_coeff",
                    });
                }
                if a < 0.0 || b < 0.0 || (a == 0.0 && b == 0.0) {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "damping_definition",
                        id,
                        reason: "Rayleigh coefficients alpha and beta must be non-negative and not both zero".to_string(),
                    });
                }
                if let Some([f1, f2]) = reference_frequencies_hz {
                    if !f1.is_finite() || !f2.is_finite() || f1.value() <= 0.0 || f2.value() <= 0.0
                    {
                        return Err(StructuralValidationError::InvalidGeometry {
                            entity: "damping_definition",
                            id,
                            reason: "Rayleigh reference frequencies must be finite and positive"
                                .to_string(),
                        });
                    }
                    if (f2.value() - f1.value()).abs() <= 1.0e-9 {
                        return Err(StructuralValidationError::InvalidGeometry {
                            entity: "damping_definition",
                            id,
                            reason: "Rayleigh reference frequencies f1 and f2 must be distinct"
                                .to_string(),
                        });
                    }
                }
                Ok(())
            }
            Self::PerModeDamping {
                mode_damping_ratios,
                default_ratio,
            } => {
                check_zeta(*default_ratio, "default_ratio")?;
                if mode_damping_ratios.is_empty() {
                    return Err(StructuralValidationError::EmptyCollection {
                        entity: "damping_definition",
                        id,
                        field: "mode_damping_ratios",
                    });
                }
                for (&mode_num, &ratio) in mode_damping_ratios {
                    if mode_num == 0 {
                        return Err(StructuralValidationError::InvalidGeometry {
                            entity: "damping_definition",
                            id,
                            reason: "Mode numbers in PerModeDamping must be >= 1".to_string(),
                        });
                    }
                    check_zeta(ratio, "mode_damping_ratios")?;
                }
                Ok(())
            }
        }
    }
}

/// Named structural damping definition with explicit provenance tracking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralDampingDefinition {
    pub id: u32,
    pub name: String,
    pub model: DampingModel,
    pub provenance: InputProvenanceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Mass matrix formulation used during modal eigensolver computation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MassMatrixType {
    Consistent,
    DiagonalLumped,
    DiagonalLumpedWithRotational,
}

/// Numerical eigensolver algorithm for natural frequencies and mode shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModalEigenSolverMethod {
    Lanczos,
    SubspaceIteration,
    RootCharacteristicPolynomial,
    Feast,
}

/// Configuration for natural frequency and mode-shape modal analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralModalAnalysisSettings {
    pub id: u32,
    pub name: String,
    pub mode_count: u32,
    pub mass_matrix_type: MassMatrixType,
    pub eigen_solver: ModalEigenSolverMethod,
    #[serde(default)]
    pub neglect_masses_in_z: bool,
    /// Dimensionless minimum cumulative effective modal mass ratio target (e.g. `0.90`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_cumulative_mass_ratio: Option<NonNegativeFactor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Global excitation axis along which a base acceleration time history acts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "axis", content = "vector")]
pub enum ExcitationAxis {
    GlobalX,
    GlobalY,
    GlobalZ,
    /// Dimensionless spatial unit direction vector `[dx, dy, dz]` (must be non-zero).
    ArbitraryVector([f64; 3]),
}

/// Explicit source unit tag recorded when importing accelerogram samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AccelerationUnitTag {
    MetersPerSecondSquared,
    StandardGravityG,
    CentimetersPerSecondSquared,
}

/// One normalized `(t, a)` ground-acceleration sample stored strictly in SI `(s, m/s²)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AccelerationSample {
    pub time: TimeS,
    pub acceleration: AccelerationMps2,
}

/// Explicit origin classification of a ground-motion accelerogram record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum AccelerogramSourceKind {
    /// Official competition / regulatory strong-motion record (e.g., verified KYH1/KYH2).
    OfficialRecord,
    /// Laboratory shake-table / sensor measurement.
    Measured,
    /// Synthetic or analytical test waveform (must never pass as official competition evidence).
    SyntheticTest,
    /// Assumed / engineering-judgment waveform.
    Assumed,
    /// Missing or unverified origin.
    #[default]
    Unknown,
}

/// Typed, monotonic ground-motion accelerogram stored strictly in SI `s` and `m/s²`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AccelerationTimeHistory {
    pub id: u32,
    pub name: String,
    pub source_unit: AccelerationUnitTag,
    pub samples: Vec<AccelerationSample>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_reference: Option<String>,
    #[serde(default)]
    pub source_kind: AccelerogramSourceKind,
    pub provenance: InputProvenanceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

impl AccelerationTimeHistory {
    /// Builds an accelerogram from uniformly spaced samples expressed in standard gravity `g₀`.
    pub fn from_uniform_g0(
        id: u32,
        name: impl Into<String>,
        dt: TimeS,
        values_g0: &[f64],
        provenance: InputProvenanceStatus,
        source_reference: Option<String>,
    ) -> Result<Self, StructuralValidationError> {
        let mut samples = Vec::with_capacity(values_g0.len());
        let dt_val = dt.value();
        for (idx, &a_g) in values_g0.iter().enumerate() {
            samples.push(AccelerationSample {
                time: TimeS::new((idx as f64) * dt_val),
                acceleration: AccelerationMps2::new(a_g * STANDARD_GRAVITY_M_S2),
            });
        }
        let record = Self {
            id,
            name: name.into(),
            source_unit: AccelerationUnitTag::StandardGravityG,
            samples,
            source_reference,
            source_kind: AccelerogramSourceKind::Unknown,
            provenance,
            comment: None,
        };
        record.validate()?;
        Ok(record)
    }

    /// Builds an accelerogram from uniformly spaced samples expressed in SI `m/s²`.
    pub fn from_uniform_mps2(
        id: u32,
        name: impl Into<String>,
        dt: TimeS,
        values_mps2: &[f64],
        provenance: InputProvenanceStatus,
        source_reference: Option<String>,
    ) -> Result<Self, StructuralValidationError> {
        let mut samples = Vec::with_capacity(values_mps2.len());
        let dt_val = dt.value();
        for (idx, &a) in values_mps2.iter().enumerate() {
            samples.push(AccelerationSample {
                time: TimeS::new((idx as f64) * dt_val),
                acceleration: AccelerationMps2::new(a),
            });
        }
        let record = Self {
            id,
            name: name.into(),
            source_unit: AccelerationUnitTag::MetersPerSecondSquared,
            samples,
            source_reference,
            source_kind: AccelerogramSourceKind::Unknown,
            provenance,
            comment: None,
        };
        record.validate()?;
        Ok(record)
    }

    /// Returns true iff this accelerogram is an `OfficialRecord` or `Measured` record with
    /// `Measured` provenance and a non-empty `source_reference`.
    pub fn is_official_or_measured(&self) -> bool {
        matches!(
            self.source_kind,
            AccelerogramSourceKind::OfficialRecord | AccelerogramSourceKind::Measured
        ) && self.provenance == InputProvenanceStatus::Measured
            && self
                .source_reference
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }

    /// Peak ground acceleration magnitude (`max |a|`) in SI `m/s²`.
    pub fn peak_ground_acceleration(&self) -> AccelerationMps2 {
        let pga = self
            .samples
            .iter()
            .map(|s| s.acceleration.value().abs())
            .fold(0.0_f64, f64::max);
        AccelerationMps2::new(pga)
    }

    /// Total duration `t_last - t_first` in seconds.
    pub fn duration(&self) -> TimeS {
        match (self.samples.first(), self.samples.last()) {
            (Some(first), Some(last)) => TimeS::new(last.time.value() - first.time.value()),
            _ => TimeS::new(0.0),
        }
    }

    /// Deterministic canonical SHA-256 digest of this normalized SI time history.
    pub fn canonical_sha256(&self) -> Result<String, String> {
        let bytes = serde_json::to_vec(self)
            .map_err(|e| format!("Failed to serialize AccelerationTimeHistory: {e}"))?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        Ok(hex::encode(hasher.finalize()))
    }

    /// Validates sample finiteness, non-empty length (>= 2), and strictly increasing time stamps.
    pub fn validate(&self) -> Result<(), StructuralValidationError> {
        if self.name.trim().is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "accelerogram",
                id: self.id,
                field: "name",
            });
        }
        if self.samples.len() < 2 {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "accelerogram",
                id: self.id,
                reason: "Accelerogram must contain at least 2 time samples".to_string(),
            });
        }
        let mut prev_t: Option<f64> = None;
        for sample in &self.samples {
            if !sample.time.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "accelerogram",
                    id: self.id,
                    field: "samples.time",
                });
            }
            if !sample.acceleration.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "accelerogram",
                    id: self.id,
                    field: "samples.acceleration",
                });
            }
            if sample.time.value() < 0.0 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "accelerogram",
                    id: self.id,
                    reason: format!("Negative accelerogram timestamp {} s", sample.time.value()),
                });
            }
            if let Some(pt) = prev_t {
                if sample.time.value() <= pt {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "accelerogram",
                        id: self.id,
                        reason: format!(
                            "Accelerogram timestamps must be strictly increasing ({:.6} s <= {:.6} s)",
                            sample.time.value(),
                            pt
                        ),
                    });
                }
            }
            prev_t = Some(sample.time.value());
        }
        Ok(())
    }
}

/// Time integration scheme for linear/modal dynamic response analysis.
///
/// Numerical algorithm parameters (`gamma`, `beta`, `alpha`) are intentionally stored as
/// dimensionless integrator scalars governed by unconditional-stability inequalities.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "scheme")]
pub enum TimeIntegrationScheme {
    NewmarkBeta {
        gamma: f64,
        beta: f64,
    },
    HhtAlpha {
        alpha: f64,
    },
    ModalSuperposition {
        include_all_defined_modes: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode_limit: Option<u32>,
    },
    LinearAcceleration,
}

impl TimeIntegrationScheme {
    pub fn validate(&self, id: u32) -> Result<(), StructuralValidationError> {
        match self {
            Self::NewmarkBeta { gamma, beta } => {
                if !gamma.is_finite() || !beta.is_finite() {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "time_history_analysis_settings",
                        id,
                        field: "integration_scheme",
                    });
                }
                let min_beta = 0.25 * (gamma + 0.5) * (gamma + 0.5);
                if *gamma < 0.5 - 1.0e-12 || *beta < min_beta - 1.0e-12 {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "time_history_analysis_settings",
                        id,
                        reason: format!(
                            "Unconditionally stable Newmark-Beta requires gamma >= 0.5 and beta >= 0.25*(gamma+0.5)^2 ({min_beta:.4}), got gamma={gamma}, beta={beta}"
                        ),
                    });
                }
                Ok(())
            }
            Self::HhtAlpha { alpha } => {
                if !alpha.is_finite() {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "time_history_analysis_settings",
                        id,
                        field: "alpha",
                    });
                }
                if *alpha < (-1.0 / 3.0) - 1.0e-12 || *alpha > 0.0 {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "time_history_analysis_settings",
                        id,
                        reason: format!(
                            "HHT-Alpha parameter must satisfy -1/3 <= alpha <= 0, got {alpha}"
                        ),
                    });
                }
                Ok(())
            }
            Self::ModalSuperposition {
                include_all_defined_modes,
                mode_limit,
            } => {
                if !include_all_defined_modes && mode_limit.is_none_or(|m| m == 0) {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "time_history_analysis_settings",
                        id,
                        reason: "ModalSuperposition without include_all_defined_modes requires positive mode_limit".to_string(),
                    });
                }
                Ok(())
            }
            Self::LinearAcceleration => Ok(()),
        }
    }
}

/// Solver parameters for a transient time-history dynamic analysis run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralTimeHistoryAnalysisSettings {
    pub id: u32,
    pub name: String,
    pub integration_scheme: TimeIntegrationScheme,
    pub time_step: TimeS,
    pub duration: TimeS,
    pub output_interval_steps: u32,
    pub damping_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal_analysis_setting_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Single-axis ground excitation binding inside a time-history case.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TimeHistoryExcitation {
    pub accelerogram_id: u32,
    pub direction: ExcitationAxis,
    /// Dimensionless amplitude scale multiplier for the referenced accelerogram.
    pub scale_factor: FiniteFactor,
    pub arrival_time_offset: TimeS,
}

/// Complete dynamic time-history load & analysis execution case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralTimeHistoryCase {
    pub id: u32,
    pub name: String,
    pub analysis_setting_id: u32,
    pub excitations: Vec<TimeHistoryExcitation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_load_case_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub load_to_mass_conversion_ids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Cross-validates all dynamic definitions against base structural nodes and load cases.
#[allow(clippy::too_many_arguments)]
pub fn validate_dynamic_definitions(
    nodes: &[StructuralNode],
    load_cases: &[StructuralLoadCase],
    nodal_masses: &[StructuralNodalMass],
    load_to_mass_conversions: &[LoadToMassConversion],
    damping_definitions: &[StructuralDampingDefinition],
    modal_analysis_settings: &[StructuralModalAnalysisSettings],
    accelerograms: &[AccelerationTimeHistory],
    time_history_analysis_settings: &[StructuralTimeHistoryAnalysisSettings],
    time_history_cases: &[StructuralTimeHistoryCase],
) -> Result<(), StructuralValidationError> {
    let node_set: BTreeSet<u32> = nodes.iter().map(|n| n.id).collect();
    let lc_set: BTreeSet<u32> = load_cases.iter().map(|lc| lc.id).collect();

    let mut nodal_mass_set = BTreeSet::new();
    for nm in nodal_masses {
        if !nodal_mass_set.insert(nm.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "nodal_mass",
                id: nm.id,
            });
        }
        if !node_set.contains(&nm.node_id) {
            return Err(StructuralValidationError::MissingReference {
                entity: "nodal_mass",
                id: nm.id,
                target: "node",
                target_id: nm.node_id,
            });
        }
        for (val, field) in [
            (nm.mass_x.value(), "mass_x"),
            (nm.mass_y.value(), "mass_y"),
            (nm.mass_z.value(), "mass_z"),
        ] {
            if !val.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "nodal_mass",
                    id: nm.id,
                    field,
                });
            }
            if val < 0.0 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "nodal_mass",
                    id: nm.id,
                    reason: format!("Nodal mass {field} cannot be negative ({val} kg)"),
                });
            }
        }
        for (opt, field) in [
            (nm.inertia_xx_kg_m2, "inertia_xx_kg_m2"),
            (nm.inertia_yy_kg_m2, "inertia_yy_kg_m2"),
            (nm.inertia_zz_kg_m2, "inertia_zz_kg_m2"),
        ] {
            if let Some(j) = opt {
                let jv = j.value();
                if !jv.is_finite() {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "nodal_mass",
                        id: nm.id,
                        field,
                    });
                }
                if jv < 0.0 {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "nodal_mass",
                        id: nm.id,
                        reason: format!(
                            "Nodal rotational inertia {field} cannot be negative ({jv} kg·m²)"
                        ),
                    });
                }
            }
        }
    }

    let mut ltm_set = BTreeSet::new();
    for ltm in load_to_mass_conversions {
        if !ltm_set.insert(ltm.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "load_to_mass_conversion",
                id: ltm.id,
            });
        }
        if !lc_set.contains(&ltm.load_case_id) {
            return Err(StructuralValidationError::MissingReference {
                entity: "load_to_mass_conversion",
                id: ltm.id,
                target: "load_case",
                target_id: ltm.load_case_id,
            });
        }
        if !ltm.factor.value().is_finite() {
            return Err(StructuralValidationError::NonFiniteValue {
                entity: "load_to_mass_conversion",
                id: ltm.id,
                field: "factor",
            });
        }
        if !ltm.mass_directions.iter().any(|&d| d) {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "load_to_mass_conversion",
                id: ltm.id,
                reason: "At least one mass conversion axis must be enabled".to_string(),
            });
        }
    }

    let mut damping_set = BTreeSet::new();
    for damp in damping_definitions {
        if !damping_set.insert(damp.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "damping_definition",
                id: damp.id,
            });
        }
        if damp.name.trim().is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "damping_definition",
                id: damp.id,
                field: "name",
            });
        }
        damp.model.validate(damp.id)?;
    }

    let mut modal_set = BTreeSet::new();
    for modal in modal_analysis_settings {
        if !modal_set.insert(modal.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "modal_analysis_settings",
                id: modal.id,
            });
        }
        if modal.name.trim().is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "modal_analysis_settings",
                id: modal.id,
                field: "name",
            });
        }
        if modal.mode_count == 0 {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "modal_analysis_settings",
                id: modal.id,
                reason: "mode_count must be >= 1".to_string(),
            });
        }
        if let Some(ratio) = modal.target_cumulative_mass_ratio {
            let r = ratio.value();
            if !r.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "modal_analysis_settings",
                    id: modal.id,
                    field: "target_cumulative_mass_ratio",
                });
            }
            if !(0.0 < r && r <= 1.0) {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "modal_analysis_settings",
                    id: modal.id,
                    reason: format!("target_cumulative_mass_ratio must be in (0.0, 1.0], got {r}"),
                });
            }
        }
    }

    let mut accel_set = BTreeSet::new();
    for acc in accelerograms {
        if !accel_set.insert(acc.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "accelerogram",
                id: acc.id,
            });
        }
        acc.validate()?;
    }

    let mut th_setting_set = BTreeSet::new();
    for ths in time_history_analysis_settings {
        if !th_setting_set.insert(ths.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "time_history_analysis_settings",
                id: ths.id,
            });
        }
        if ths.name.trim().is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "time_history_analysis_settings",
                id: ths.id,
                field: "name",
            });
        }
        ths.integration_scheme.validate(ths.id)?;
        if !ths.time_step.is_finite() || ths.time_step.value() <= 0.0 {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "time_history_analysis_settings",
                id: ths.id,
                reason: "time_step must be finite and strictly positive".to_string(),
            });
        }
        if !ths.duration.is_finite() || ths.duration.value() <= ths.time_step.value() {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "time_history_analysis_settings",
                id: ths.id,
                reason: "duration must exceed time_step".to_string(),
            });
        }
        if ths.output_interval_steps == 0 {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "time_history_analysis_settings",
                id: ths.id,
                reason: "output_interval_steps must be >= 1".to_string(),
            });
        }
        if !damping_set.contains(&ths.damping_id) {
            return Err(StructuralValidationError::MissingReference {
                entity: "time_history_analysis_settings",
                id: ths.id,
                target: "damping_definition",
                target_id: ths.damping_id,
            });
        }
        if let Some(modal_id) = ths.modal_analysis_setting_id {
            if !modal_set.contains(&modal_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "time_history_analysis_settings",
                    id: ths.id,
                    target: "modal_analysis_settings",
                    target_id: modal_id,
                });
            }
        } else if matches!(
            ths.integration_scheme,
            TimeIntegrationScheme::ModalSuperposition { .. }
        ) {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "time_history_analysis_settings",
                id: ths.id,
                reason: "ModalSuperposition requires modal_analysis_setting_id".to_string(),
            });
        }
    }

    let mut th_case_set = BTreeSet::new();
    for thc in time_history_cases {
        if !th_case_set.insert(thc.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "time_history_case",
                id: thc.id,
            });
        }
        if thc.name.trim().is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "time_history_case",
                id: thc.id,
                field: "name",
            });
        }
        if !th_setting_set.contains(&thc.analysis_setting_id) {
            return Err(StructuralValidationError::MissingReference {
                entity: "time_history_case",
                id: thc.id,
                target: "time_history_analysis_settings",
                target_id: thc.analysis_setting_id,
            });
        }
        if thc.excitations.is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "time_history_case",
                id: thc.id,
                field: "excitations",
            });
        }
        for exc in &thc.excitations {
            if !accel_set.contains(&exc.accelerogram_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "time_history_case",
                    id: thc.id,
                    target: "accelerogram",
                    target_id: exc.accelerogram_id,
                });
            }
            if !exc.scale_factor.value().is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "time_history_case",
                    id: thc.id,
                    field: "excitations.scale_factor",
                });
            }
            if !exc.arrival_time_offset.is_finite() || exc.arrival_time_offset.value() < 0.0 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "time_history_case",
                    id: thc.id,
                    reason: "arrival_time_offset must be finite and >= 0 s".to_string(),
                });
            }
            if let ExcitationAxis::ArbitraryVector(v) = exc.direction {
                let norm = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                if !v.iter().all(|c| c.is_finite()) || norm <= 1.0e-9 {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "time_history_case",
                        id: thc.id,
                        reason: "Arbitrary excitation vector must be finite and non-zero"
                            .to_string(),
                    });
                }
            }
        }
        if let Some(init_lc) = thc.initial_load_case_id {
            if !lc_set.contains(&init_lc) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "time_history_case",
                    id: thc.id,
                    target: "load_case",
                    target_id: init_lc,
                });
            }
        }
        for &ltm_id in &thc.load_to_mass_conversion_ids {
            if !ltm_set.contains(&ltm_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "time_history_case",
                    id: thc.id,
                    target: "load_to_mass_conversion",
                    target_id: ltm_id,
                });
            }
        }
    }

    Ok(())
}
