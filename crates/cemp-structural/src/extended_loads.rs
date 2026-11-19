//! Extended H5 structural loads (surface, line, temperature) and advanced analysis
//! configurations (stability/buckling and response spectrum) with typed SI units.

use crate::dynamic::ExcitationAxis;
use crate::{LoadDirection, StructuralLoadCase, StructuralMember, StructuralValidationError};
use cemp_units::{
    AccelerationMps2, DampingRatio, FiniteFactor, ForcePerLengthNM, PressureNPerM2,
    TemperatureDeltaK, TimeS,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A uniform distributed area load applied across one or more 2D structural surfaces (`N/m²` = Pa).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralSurfaceLoad {
    pub id: u32,
    pub load_case_id: u32,
    pub surface_ids: Vec<u32>,
    pub direction: LoadDirection,
    pub magnitude: PressureNPerM2,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// A uniform distributed line load applied along one or more structural lines (`N/m`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralLineLoad {
    pub id: u32,
    pub load_case_id: u32,
    pub line_ids: Vec<u32>,
    pub direction: LoadDirection,
    pub magnitude: ForcePerLengthNM,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Target elements for a thermal change load.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "target_kind", rename_all = "snake_case")]
pub enum TemperatureLoadTarget {
    Members { member_ids: Vec<u32> },
    Surfaces { surface_ids: Vec<u32> },
}

/// A uniform temperature change and optional cross-section/thickness gradient (`ΔT` in K).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralTemperatureLoad {
    pub id: u32,
    pub load_case_id: u32,
    pub target: TemperatureLoadTarget,
    pub uniform_temperature_change: TemperatureDeltaK,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature_gradient: Option<TemperatureDeltaK>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Linear or nonlinear elastic buckling / stability analysis formulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StabilityAnalysisType {
    EigenvalueMethod,
    IncrementalWithoutEigenvalue,
    IncrementalWithEigenvalue,
}

/// Configuration for RFEM / FEA structural stability (buckling) analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralStabilityAnalysisSettings {
    pub id: u32,
    pub name: String,
    pub analysis_type: StabilityAnalysisType,
    pub number_of_lowest_eigenvalues: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critical_load_factor_limit: Option<FiniteFactor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Single `(period, spectral_acceleration)` point on a seismic response spectrum curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ResponseSpectrumPoint {
    pub period: TimeS,
    pub acceleration: AccelerationMps2,
}

/// User-defined or code-sampled seismic response spectrum curve (`S_a(T)` in m/s²).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralResponseSpectrum {
    pub id: u32,
    pub name: String,
    pub damping_ratio: DampingRatio,
    pub points: Vec<ResponseSpectrumPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Modal periodic response combination rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpectralCombinationRule {
    Srss,
    Cqc,
}

/// Directional seismic component combination rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DirectionalCombinationRule {
    Srss,
    ScaledSum10030,
}

/// Configuration for multi-modal response spectrum seismic analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralSpectralAnalysisSettings {
    pub id: u32,
    pub name: String,
    pub modal_analysis_setting_id: u32,
    pub response_spectrum_id: u32,
    pub combination_rule: SpectralCombinationRule,
    pub directional_combination: DirectionalCombinationRule,
    pub excitation_direction: ExcitationAxis,
    pub scale_factor: FiniteFactor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Validates H5 extended loads, stability settings, and response spectrum definitions.
#[allow(clippy::too_many_arguments)]
pub fn validate_extended_loads_and_analyses(
    load_cases: &[StructuralLoadCase],
    line_ids: &BTreeSet<u32>,
    members: &[StructuralMember],
    surface_ids: &BTreeSet<u32>,
    modal_setting_ids: &BTreeSet<u32>,
    surface_loads: &[StructuralSurfaceLoad],
    line_loads: &[StructuralLineLoad],
    temperature_loads: &[StructuralTemperatureLoad],
    stability_settings: &[StructuralStabilityAnalysisSettings],
    response_spectra: &[StructuralResponseSpectrum],
    spectral_settings: &[StructuralSpectralAnalysisSettings],
) -> Result<(), StructuralValidationError> {
    let lc_set: BTreeSet<u32> = load_cases.iter().map(|lc| lc.id).collect();
    let member_set: BTreeSet<u32> = members.iter().map(|m| m.id).collect();

    let mut sl_set = BTreeSet::new();
    for sl in surface_loads {
        if !sl_set.insert(sl.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "surface_load",
                id: sl.id,
            });
        }
        if !lc_set.contains(&sl.load_case_id) {
            return Err(StructuralValidationError::MissingReference {
                entity: "surface_load",
                id: sl.id,
                target: "load_case",
                target_id: sl.load_case_id,
            });
        }
        if sl.surface_ids.is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "surface_load",
                id: sl.id,
                field: "surface_ids",
            });
        }
        for &sid in &sl.surface_ids {
            if !surface_ids.contains(&sid) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "surface_load",
                    id: sl.id,
                    target: "surface",
                    target_id: sid,
                });
            }
        }
        if !sl.magnitude.is_finite() {
            return Err(StructuralValidationError::NonFiniteValue {
                entity: "surface_load",
                id: sl.id,
                field: "magnitude",
            });
        }
    }

    let mut ll_set = BTreeSet::new();
    for ll in line_loads {
        if !ll_set.insert(ll.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "line_load",
                id: ll.id,
            });
        }
        if !lc_set.contains(&ll.load_case_id) {
            return Err(StructuralValidationError::MissingReference {
                entity: "line_load",
                id: ll.id,
                target: "load_case",
                target_id: ll.load_case_id,
            });
        }
        if ll.line_ids.is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "line_load",
                id: ll.id,
                field: "line_ids",
            });
        }
        for &lid in &ll.line_ids {
            if !line_ids.contains(&lid) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "line_load",
                    id: ll.id,
                    target: "line",
                    target_id: lid,
                });
            }
        }
        if !ll.magnitude.is_finite() {
            return Err(StructuralValidationError::NonFiniteValue {
                entity: "line_load",
                id: ll.id,
                field: "magnitude",
            });
        }
    }

    let mut tl_set = BTreeSet::new();
    for tl in temperature_loads {
        if !tl_set.insert(tl.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "temperature_load",
                id: tl.id,
            });
        }
        if !lc_set.contains(&tl.load_case_id) {
            return Err(StructuralValidationError::MissingReference {
                entity: "temperature_load",
                id: tl.id,
                target: "load_case",
                target_id: tl.load_case_id,
            });
        }
        if !tl.uniform_temperature_change.is_finite() {
            return Err(StructuralValidationError::NonFiniteValue {
                entity: "temperature_load",
                id: tl.id,
                field: "uniform_temperature_change",
            });
        }
        if let Some(grad) = &tl.temperature_gradient {
            if !grad.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "temperature_load",
                    id: tl.id,
                    field: "temperature_gradient",
                });
            }
        }
        match &tl.target {
            TemperatureLoadTarget::Members { member_ids } => {
                if member_ids.is_empty() {
                    return Err(StructuralValidationError::EmptyCollection {
                        entity: "temperature_load",
                        id: tl.id,
                        field: "member_ids",
                    });
                }
                for &mid in member_ids {
                    if !member_set.contains(&mid) {
                        return Err(StructuralValidationError::MissingReference {
                            entity: "temperature_load",
                            id: tl.id,
                            target: "member",
                            target_id: mid,
                        });
                    }
                }
            }
            TemperatureLoadTarget::Surfaces { surface_ids: sids } => {
                if sids.is_empty() {
                    return Err(StructuralValidationError::EmptyCollection {
                        entity: "temperature_load",
                        id: tl.id,
                        field: "surface_ids",
                    });
                }
                for &sid in sids {
                    if !surface_ids.contains(&sid) {
                        return Err(StructuralValidationError::MissingReference {
                            entity: "temperature_load",
                            id: tl.id,
                            target: "surface",
                            target_id: sid,
                        });
                    }
                }
            }
        }
    }

    let mut stab_set = BTreeSet::new();
    for st in stability_settings {
        if !stab_set.insert(st.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "stability_analysis_setting",
                id: st.id,
            });
        }
        if st.name.trim().is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "stability_analysis_setting",
                id: st.id,
                field: "name",
            });
        }
        if st.number_of_lowest_eigenvalues == 0 {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "stability_analysis_setting",
                id: st.id,
                reason: "number_of_lowest_eigenvalues must be >= 1".to_string(),
            });
        }
        if let Some(lim) = st.critical_load_factor_limit {
            if !lim.value().is_finite() || lim.value() <= 0.0 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "stability_analysis_setting",
                    id: st.id,
                    reason: "critical_load_factor_limit must be finite and > 0".to_string(),
                });
            }
        }
    }

    let mut spec_set = BTreeSet::new();
    for sp in response_spectra {
        if !spec_set.insert(sp.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "response_spectrum",
                id: sp.id,
            });
        }
        if sp.name.trim().is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "response_spectrum",
                id: sp.id,
                field: "name",
            });
        }
        if sp.points.len() < 2 {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "response_spectrum",
                id: sp.id,
                reason: "Response spectrum requires at least 2 (period, acceleration) points"
                    .to_string(),
            });
        }
        let mut prev_t: Option<f64> = None;
        for pt in &sp.points {
            if !pt.period.is_finite() || pt.period.value() < 0.0 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "response_spectrum",
                    id: sp.id,
                    reason: "Response spectrum period must be finite and >= 0".to_string(),
                });
            }
            if !pt.acceleration.is_finite() || pt.acceleration.value() < 0.0 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "response_spectrum",
                    id: sp.id,
                    reason: "Response spectrum acceleration must be finite and >= 0".to_string(),
                });
            }
            if let Some(prev) = prev_t {
                if pt.period.value() <= prev {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "response_spectrum",
                        id: sp.id,
                        reason: "Response spectrum periods must be strictly increasing".to_string(),
                    });
                }
            }
            prev_t = Some(pt.period.value());
        }
    }

    let mut spectral_set = BTreeSet::new();
    for ss in spectral_settings {
        if !spectral_set.insert(ss.id) {
            return Err(StructuralValidationError::DuplicateId {
                entity: "spectral_analysis_setting",
                id: ss.id,
            });
        }
        if ss.name.trim().is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "spectral_analysis_setting",
                id: ss.id,
                field: "name",
            });
        }
        if !modal_setting_ids.contains(&ss.modal_analysis_setting_id) {
            return Err(StructuralValidationError::MissingReference {
                entity: "spectral_analysis_setting",
                id: ss.id,
                target: "modal_analysis_setting",
                target_id: ss.modal_analysis_setting_id,
            });
        }
        if !spec_set.contains(&ss.response_spectrum_id) {
            return Err(StructuralValidationError::MissingReference {
                entity: "spectral_analysis_setting",
                id: ss.id,
                target: "response_spectrum",
                target_id: ss.response_spectrum_id,
            });
        }
        if !ss.scale_factor.value().is_finite() || ss.scale_factor.value() <= 0.0 {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "spectral_analysis_setting",
                id: ss.id,
                reason: "scale_factor must be finite and > 0".to_string(),
            });
        }
    }

    Ok(())
}
