//! Typed CSI SAP2000 adapter extension models and unit-preset mappings (`cemp.sap2000.extensions.v1`).
//!
//! Keeps SAP2000-specific metadata strongly typed and explicitly bound to SI conversion
//! semantics without polluting the vendor-neutral [`crate::ExtendedStructuralModel`] core.

use crate::verification::{
    InputProvenanceStatus, SupportReactionConvention, UnsupportedEntityKind,
    UnsupportedEntityNotice,
};
use crate::{
    CombinationType, DampingModel, ExcitationAxis, ExtendedStructuralModel, LineType,
    LoadActionCategory, LoadCombinationItem, MaterialCategory, MaterialReference,
    RawResultUnitMetadata, RotationalDofBehavior, StructuralCrossSection,
    StructuralDynamicResultBundle, StructuralDynamicResultSet, StructuralLine, StructuralLoadCase,
    StructuralLoadCombination, StructuralLoadingMetadata, StructuralMaterial, StructuralMember,
    StructuralMemberHinge, StructuralMemberInternalForce, StructuralModalModeResult,
    StructuralModalModeShapeNode, StructuralModalResultSet, StructuralModel,
    StructuralModelMetadata, StructuralNodalDisplacement, StructuralNodalMass,
    StructuralNodalSupport, StructuralNode, StructuralOrthotropicMaterial, StructuralResultBundle,
    StructuralResultSet, StructuralResultSource, StructuralSupportReaction, StructuralSurface,
    StructuralSurfaceClassification, StructuralSurfaceInternalForce, StructuralSurfaceLocalAxes,
    StructuralSurfaceThickness, StructuralTimeHistoryResultSet, SurfaceStiffnessType,
    TimeHistoryPeakResponse, TimeHistoryStepPoint, TimeHistoryStepSeries, TranslationalDofBehavior,
    STRUCTURAL_DYNAMIC_RESULTS_SCHEMA_VERSION, STRUCTURAL_RESULTS_SCHEMA_VERSION,
};
use cemp_units::{
    AccelerationMps2, AngleRad, AngularFrequencyRadS, AreaM2, DensityKgM3, FiniteFactor, ForceN,
    ForcePerLengthNM, FrequencyHz, LengthMeter, MassKg, MomentNm, MomentPerLengthNmM, PoissonRatio,
    RotationalInertiaKgM2, RotationalStiffnessNmRad, SecondMomentOfAreaM4, SpecificWeightNM3,
    StressPa, ThermalExpansionPerK, TimeS, TranslationalStiffnessNM,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Schema version for typed SAP2000 extension metadata.
pub const SAP2000_EXTENSIONS_SCHEMA_VERSION: &str = "cemp.sap2000.extensions.v1";

/// Errors arising from SAP2000 extension metadata validation.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum Sap2000ExtensionError {
    #[error("Unsupported SAP2000 extension schema_version '{found}'; expected '{expected}'")]
    UnsupportedSchemaVersion { found: String, expected: String },
    #[error("SAP2000 extension field '{field}' must be non-empty trimmed text")]
    EmptyField { field: &'static str },
    #[error("SAP2000 model_file_name '{0}' must be a basename without directory traversal")]
    InvalidModelFileName(String),
}

/// Explicit CSI SAP2000 `eUnits` preset enum covering all 16 CSI OAPI unit systems
/// (`SAP2000v1.eUnits` `1..=16`) and preventing implicit unit assumptions.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000UnitPreset {
    /// `lb, in, F` (`eUnits.lb_in_F = 1`)
    LbInF,
    /// `lb, ft, F` (`eUnits.lb_ft_F = 2`)
    LbFtF,
    /// `kip, in, F` (`eUnits.kip_in_F = 3`)
    KipInF,
    /// `kip, ft, F` (`eUnits.kip_ft_F = 4`)
    KipFtF,
    /// `kN, mm, C` (`eUnits.kN_mm_C = 5`)
    KnMmC,
    /// `kN, m, C` (`eUnits.kN_m_C = 6`)
    KnMeterC,
    /// `kgf, mm, C` (`eUnits.kgf_mm_C = 7`)
    KgfMmC,
    /// `kgf, m, C` (`eUnits.kgf_m_C = 8`)
    KgfMeterC,
    /// `N, mm, C` (`eUnits.N_mm_C = 9`)
    NMmC,
    /// `N, m, C` (`eUnits.N_m_C = 10`)
    NMeterC,
    /// `Ton, mm, C` (`eUnits.Ton_mm_C = 11`)
    TonMmC,
    /// `Ton, m, C` (`eUnits.Ton_m_C = 12`)
    TonMeterC,
    /// `kN, cm, C` (`eUnits.kN_cm_C = 13`)
    KnCmC,
    /// `kgf, cm, C` (`eUnits.kgf_cm_C = 14`)
    KgfCmC,
    /// `N, cm, C` (`eUnits.N_cm_C = 15`)
    NCmC,
    /// `Ton, cm, C` (`eUnits.Ton_cm_C = 16`)
    TonCmC,
}

impl Sap2000UnitPreset {
    /// All 16 CSI SAP2000 `eUnits` presets in numeric enum order (`1..=16`).
    pub const ALL: [Self; 16] = [
        Self::LbInF,
        Self::LbFtF,
        Self::KipInF,
        Self::KipFtF,
        Self::KnMmC,
        Self::KnMeterC,
        Self::KgfMmC,
        Self::KgfMeterC,
        Self::NMmC,
        Self::NMeterC,
        Self::TonMmC,
        Self::TonMeterC,
        Self::KnCmC,
        Self::KgfCmC,
        Self::NCmC,
        Self::TonCmC,
    ];

    /// Returns the CSI SAP2000 `eUnits` integer code (`1..=16`).
    pub const fn sap2000_eunits_code(self) -> i32 {
        match self {
            Self::LbInF => 1,
            Self::LbFtF => 2,
            Self::KipInF => 3,
            Self::KipFtF => 4,
            Self::KnMmC => 5,
            Self::KnMeterC => 6,
            Self::KgfMmC => 7,
            Self::KgfMeterC => 8,
            Self::NMmC => 9,
            Self::NMeterC => 10,
            Self::TonMmC => 11,
            Self::TonMeterC => 12,
            Self::KnCmC => 13,
            Self::KgfCmC => 14,
            Self::NCmC => 15,
            Self::TonCmC => 16,
        }
    }

    /// Maps a CSI SAP2000 `eUnits` integer code (`1..=16`) back to a typed preset.
    pub const fn from_sap2000_eunits_code(code: i32) -> Option<Self> {
        match code {
            1 => Some(Self::LbInF),
            2 => Some(Self::LbFtF),
            3 => Some(Self::KipInF),
            4 => Some(Self::KipFtF),
            5 => Some(Self::KnMmC),
            6 => Some(Self::KnMeterC),
            7 => Some(Self::KgfMmC),
            8 => Some(Self::KgfMeterC),
            9 => Some(Self::NMmC),
            10 => Some(Self::NMeterC),
            11 => Some(Self::TonMmC),
            12 => Some(Self::TonMeterC),
            13 => Some(Self::KnCmC),
            14 => Some(Self::KgfCmC),
            15 => Some(Self::NCmC),
            16 => Some(Self::TonCmC),
            _ => None,
        }
    }

    /// Returns `(force_to_newtons, length_to_meters)` deterministic SI scale factors.
    pub const fn to_si_factors(self) -> (f64, f64) {
        match self {
            Self::LbInF => (4.448_221_615_260_5, 0.0254),
            Self::LbFtF => (4.448_221_615_260_5, 0.3048),
            Self::KipInF => (4_448.221_615_260_5, 0.0254),
            Self::KipFtF => (4_448.221_615_260_5, 0.3048),
            Self::KnMmC => (1_000.0, 0.001),
            Self::KnMeterC => (1_000.0, 1.0),
            Self::KgfMmC => (9.80665, 0.001),
            Self::KgfMeterC => (9.80665, 1.0),
            Self::NMmC => (1.0, 0.001),
            Self::NMeterC => (1.0, 1.0),
            Self::TonMmC => (9_806.65, 0.001),
            Self::TonMeterC => (9_806.65, 1.0),
            Self::KnCmC => (1_000.0, 0.01),
            Self::KgfCmC => (9.80665, 0.01),
            Self::NCmC => (1.0, 0.01),
            Self::TonCmC => (9_806.65, 0.01),
        }
    }

    /// Returns complete deterministic SI conversion factors for all structural quantities.
    pub fn si_factors(self) -> Sap2000SiFactors {
        let (f, l) = self.to_si_factors();
        Sap2000SiFactors {
            force_to_n: f,
            length_to_m: l,
            stress_to_pa: f / (l * l),
            area_to_m2: l * l,
            i4_to_m4: l.powi(4),
            unit_weight_to_nm3: f / l.powi(3),
            density_to_kgm3: f / l.powi(4),
            mass_to_kg: f / l,
            trans_stiffness_to_nm: f / l,
            rot_stiffness_to_nm_rad: f * l,
        }
    }
}

/// Complete SI conversion multipliers derived from a CSI SAP2000 `eUnits` preset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sap2000SiFactors {
    pub force_to_n: f64,
    pub length_to_m: f64,
    pub stress_to_pa: f64,
    pub area_to_m2: f64,
    pub i4_to_m4: f64,
    pub unit_weight_to_nm3: f64,
    pub density_to_kgm3: f64,
    pub mass_to_kg: f64,
    pub trans_stiffness_to_nm: f64,
    pub rot_stiffness_to_nm_rad: f64,
}

/// Typed SAP2000 load pattern descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000LoadPatternRef {
    pub name: String,
    pub pattern_type: String,
    pub self_weight_multiplier_milli: i64,
}

/// Typed SAP2000 load combination descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000LoadComboRef {
    pub name: String,
    pub combo_type: String,
    pub case_names: Vec<String>,
}

/// Typed SAP2000 model metadata and provenance stored alongside canonical structural models.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ModelMetadata {
    pub schema_version: String,
    pub model_file_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap2000_version_hint: Option<String>,
    pub unit_preset: Sap2000UnitPreset,
    #[serde(default)]
    pub load_patterns: Vec<Sap2000LoadPatternRef>,
    #[serde(default)]
    pub load_combos: Vec<Sap2000LoadComboRef>,
    #[serde(default)]
    pub is_mock_data: bool,
}

impl Sap2000ModelMetadata {
    /// Validates SAP2000 metadata fields and path safety.
    pub fn validate(&self) -> Result<(), Sap2000ExtensionError> {
        if self.schema_version != SAP2000_EXTENSIONS_SCHEMA_VERSION {
            return Err(Sap2000ExtensionError::UnsupportedSchemaVersion {
                found: self.schema_version.clone(),
                expected: SAP2000_EXTENSIONS_SCHEMA_VERSION.to_string(),
            });
        }
        let fname = self.model_file_name.trim();
        if fname.is_empty() || fname != self.model_file_name {
            return Err(Sap2000ExtensionError::EmptyField {
                field: "model_file_name",
            });
        }
        if fname.contains('/')
            || fname.contains('\\')
            || fname.contains("..")
            || fname.chars().any(|c| c.is_control())
        {
            return Err(Sap2000ExtensionError::InvalidModelFileName(
                self.model_file_name.clone(),
            ));
        }
        for lp in &self.load_patterns {
            if lp.name.trim().is_empty() {
                return Err(Sap2000ExtensionError::EmptyField {
                    field: "load_patterns[].name",
                });
            }
            if lp.pattern_type.trim().is_empty() {
                return Err(Sap2000ExtensionError::EmptyField {
                    field: "load_patterns[].pattern_type",
                });
            }
        }
        for lc in &self.load_combos {
            if lc.name.trim().is_empty() {
                return Err(Sap2000ExtensionError::EmptyField {
                    field: "load_combos[].name",
                });
            }
        }
        Ok(())
    }
}

/// Schema version for SAP2000 string-name <-> CEMP `u32` ID mapping.
pub const SAP2000_NAME_MAP_SCHEMA_VERSION: &str = "cemp.sap2000.name_map.v1";

/// Deterministic bidirectional mapping between SAP2000 string names and typed CEMP `u32` IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000NameMap {
    pub schema_version: String,
    pub joints: BTreeMap<String, u32>,
    pub frames: BTreeMap<String, u32>,
    pub areas: BTreeMap<String, u32>,
    pub materials: BTreeMap<String, u32>,
    pub orthotropic_materials: BTreeMap<String, u32>,
    pub frame_sections: BTreeMap<String, u32>,
    pub area_sections: BTreeMap<String, u32>,
    pub load_cases: BTreeMap<String, u32>,
    pub load_combos: BTreeMap<String, u32>,
}

impl Default for Sap2000NameMap {
    fn default() -> Self {
        Self {
            schema_version: SAP2000_NAME_MAP_SCHEMA_VERSION.to_string(),
            joints: BTreeMap::new(),
            frames: BTreeMap::new(),
            areas: BTreeMap::new(),
            materials: BTreeMap::new(),
            orthotropic_materials: BTreeMap::new(),
            frame_sections: BTreeMap::new(),
            area_sections: BTreeMap::new(),
            load_cases: BTreeMap::new(),
            load_combos: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawJoint {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub restraint: [bool; 6],
    pub spring: [f64; 6],
    pub mass: [f64; 6],
    pub local_axes_deg: [f64; 3],
    #[serde(default)]
    pub local_axes_advanced: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawFrame {
    pub name: String,
    pub point1: String,
    pub point2: String,
    pub section_name: String,
    #[serde(default)]
    pub auto_select_list: Option<String>,
    #[serde(default)]
    pub frame_type: Option<String>,
    pub release_i: [bool; 6],
    pub release_j: [bool; 6],
    pub release_start_stiffness: [f64; 6],
    pub release_end_stiffness: [f64; 6],
    pub local_axis_angle_deg: f64,
    #[serde(default)]
    pub local_axes_advanced: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawArea {
    pub name: String,
    pub point_names: Vec<String>,
    pub property_name: String,
    pub local_axis_angle_deg: f64,
    #[serde(default)]
    pub local_axes_advanced: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawMaterial {
    pub name: String,
    pub mat_type: String,
    pub sym_type: i32,
    pub unit_weight: f64,
    pub mass_density: f64,
    #[serde(default)]
    pub e: Option<f64>,
    #[serde(default)]
    pub nu: Option<f64>,
    #[serde(default)]
    pub alpha: Option<f64>,
    #[serde(default)]
    pub g: Option<f64>,
    #[serde(default)]
    pub e_ortho: Option<[f64; 3]>,
    /// CSI U12, U13 and U23 use the second-direction modulus in compliance.
    #[serde(default)]
    pub nu_ortho: Option<[f64; 3]>,
    #[serde(default)]
    pub alpha_ortho: Option<[f64; 3]>,
    #[serde(default)]
    pub g_ortho: Option<[f64; 3]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawFrameSection {
    pub name: String,
    pub prop_type: String,
    #[serde(default)]
    pub material_name: Option<String>,
    pub area: f64,
    pub as2: f64,
    pub as3: f64,
    pub torsion: f64,
    pub i22: f64,
    pub i33: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawAreaSection {
    pub name: String,
    pub prop_type_code: i32,
    pub shell_type_code: i32,
    pub include_drilling_dof: bool,
    pub material_name: String,
    pub mat_angle_deg: f64,
    pub thickness: f64,
    pub bending_thickness: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawLoadPattern {
    pub name: String,
    pub pattern_type: String,
    pub self_weight_multiplier: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawLoadCase {
    pub name: String,
    pub case_type: String,
    pub sub_type: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawLoadComboItem {
    pub cname_type: String,
    pub cname: String,
    pub scale_factor: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawLoadCombo {
    pub name: String,
    pub combo_type_code: i32,
    pub items: Vec<Sap2000RawLoadComboItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawMassSourceLoad {
    pub load_pattern: String,
    pub scale_factor: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawMassSource {
    pub name: String,
    pub mass_from_elements: bool,
    pub mass_from_masses: bool,
    pub mass_from_loads: bool,
    pub is_default: bool,
    pub loads: Vec<Sap2000RawMassSourceLoad>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000DatabaseTablesCrossCheck {
    pub joint_coordinates_table_available: bool,
    pub joint_coordinates_row_count: i32,
    pub matches_oapi_joint_count: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawUnsupportedNotice {
    pub kind: String,
    #[serde(default)]
    pub entity_id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    pub reason: String,
}

/// Complete raw OAPI snapshot returned by the C# SAP2000 worker before SI mapping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawModelSnapshot {
    pub database_eunits_code: i32,
    pub present_eunits_code: i32,
    pub coord_system: String,
    pub joints: Vec<Sap2000RawJoint>,
    pub frames: Vec<Sap2000RawFrame>,
    pub areas: Vec<Sap2000RawArea>,
    pub materials: Vec<Sap2000RawMaterial>,
    pub frame_sections: Vec<Sap2000RawFrameSection>,
    pub area_sections: Vec<Sap2000RawAreaSection>,
    pub load_patterns: Vec<Sap2000RawLoadPattern>,
    pub load_cases: Vec<Sap2000RawLoadCase>,
    pub load_combos: Vec<Sap2000RawLoadCombo>,
    pub mass_sources: Vec<Sap2000RawMassSource>,
    #[serde(default)]
    pub database_tables_cross_check: Option<Sap2000DatabaseTablesCrossCheck>,
    #[serde(default)]
    pub unsupported_notices: Vec<Sap2000RawUnsupportedNotice>,
}

/// Typed result of mapping a live/mock SAP2000 snapshot into CEMP canonical SI models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000MappedModel {
    pub extended_model: ExtendedStructuralModel,
    pub sap2000_metadata: Sap2000ModelMetadata,
    pub name_map: Sap2000NameMap,
    pub unsupported_entities: Vec<UnsupportedEntityNotice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_tables_cross_check: Option<Sap2000DatabaseTablesCrossCheck>,
}

fn map_sap_mat_category(mat_type: &str) -> MaterialCategory {
    match mat_type.to_ascii_lowercase().as_str() {
        "steel" | "coldformed" | "rebar" | "tendon" => MaterialCategory::Steel,
        "concrete" => MaterialCategory::Concrete,
        "aluminum" => MaterialCategory::Aluminum,
        "masonry" => MaterialCategory::Masonry,
        _ => MaterialCategory::Other,
    }
}

fn map_sap_load_category(name: &str, pattern_type: Option<&str>) -> LoadActionCategory {
    if let Some(pt) = pattern_type {
        match pt.to_ascii_lowercase().as_str() {
            "dead" | "superdead" | "deadwearing" | "deadwater" | "deadmanufacture" => {
                return LoadActionCategory::Permanent;
            }
            "live" | "reducelive" | "rooflive" | "patternlive" => {
                return LoadActionCategory::Variable;
            }
            "wind" => return LoadActionCategory::Wind,
            "quake" | "quakedrift" | "quakeverticalonly" => return LoadActionCategory::Seismic,
            "snow" | "snowhighaltitude" => return LoadActionCategory::Snow,
            "temperature" | "temperaturegradient" => return LoadActionCategory::Temperature,
            _ => {}
        }
    }
    let upper = name.to_ascii_uppercase();
    if upper.contains("DEAD") || upper == "DL" || upper == "G" {
        LoadActionCategory::Permanent
    } else if upper.contains("LIVE") || upper == "LL" || upper == "Q" {
        LoadActionCategory::Variable
    } else if upper.contains("WIND") || upper.starts_with('W') {
        LoadActionCategory::Wind
    } else if upper.contains("EQ") || upper.contains("SEIS") || upper.contains("KYH") {
        LoadActionCategory::Seismic
    } else {
        LoadActionCategory::Other
    }
}

fn map_trans_dof(restrained: bool, spring_raw: f64, factor: f64) -> TranslationalDofBehavior {
    if restrained {
        TranslationalDofBehavior::Fixed
    } else if spring_raw > 0.0 && spring_raw.is_finite() {
        TranslationalDofBehavior::Spring(TranslationalStiffnessNM::new(spring_raw * factor))
    } else {
        TranslationalDofBehavior::Free
    }
}

fn map_rot_dof(restrained: bool, spring_raw: f64, factor: f64) -> RotationalDofBehavior {
    if restrained {
        RotationalDofBehavior::Fixed
    } else if spring_raw > 0.0 && spring_raw.is_finite() {
        RotationalDofBehavior::Spring(RotationalStiffnessNmRad::new(spring_raw * factor))
    } else {
        RotationalDofBehavior::Free
    }
}

fn map_release_trans(released: bool, spring_raw: f64, factor: f64) -> TranslationalDofBehavior {
    if !released {
        TranslationalDofBehavior::Fixed
    } else if spring_raw > 0.0 && spring_raw.is_finite() {
        TranslationalDofBehavior::Spring(TranslationalStiffnessNM::new(spring_raw * factor))
    } else {
        TranslationalDofBehavior::Free
    }
}

fn map_release_rot(released: bool, spring_raw: f64, factor: f64) -> RotationalDofBehavior {
    if !released {
        RotationalDofBehavior::Fixed
    } else if spring_raw > 0.0 && spring_raw.is_finite() {
        RotationalDofBehavior::Spring(RotationalStiffnessNmRad::new(spring_raw * factor))
    } else {
        RotationalDofBehavior::Free
    }
}

/// Converts a raw CSI SAP2000 OAPI snapshot into a validated SI [`ExtendedStructuralModel`]
/// plus [`Sap2000ModelMetadata`], [`Sap2000NameMap`], and explicit [`UnsupportedEntityNotice`] items.
pub fn map_sap2000_snapshot_to_extended_model(
    model_file_name: &str,
    software_version_hint: Option<&str>,
    is_mock_data: bool,
    snapshot: &Sap2000RawModelSnapshot,
) -> Result<Sap2000MappedModel, String> {
    let unit_preset = Sap2000UnitPreset::from_sap2000_eunits_code(snapshot.present_eunits_code)
        .ok_or_else(|| {
            format!(
                "Unsupported SAP2000 present_eunits_code '{}'",
                snapshot.present_eunits_code
            )
        })?;
    let f = unit_preset.si_factors();

    let mut name_map = Sap2000NameMap::default();
    let mut unsupported: Vec<UnsupportedEntityNotice> = snapshot
        .unsupported_notices
        .iter()
        .map(|n| UnsupportedEntityNotice {
            kind: match n.kind.as_str() {
                "surface_2d" => UnsupportedEntityKind::Surface2D,
                "dynamic_analysis" => UnsupportedEntityKind::DynamicAnalysis,
                "non_linear_material" => UnsupportedEntityKind::NonLinearMaterial,
                "non_linear_support_or_hinge" => UnsupportedEntityKind::NonLinearSupportOrHinge,
                _ => UnsupportedEntityKind::Other,
            },
            entity_id: n.entity_id.clone(),
            name: n.name.clone(),
            reason: n.reason.clone(),
            blocking_for_level7: true,
        })
        .collect();

    // 1. Materials (isotropic & orthotropic)
    let mut materials = Vec::new();
    let mut ortho_materials = Vec::new();
    let mut mat_ref_by_name: BTreeMap<String, MaterialReference> = BTreeMap::new();
    let mut iso_id: u32 = 1;
    let mut ortho_id: u32 = 1;

    for m in &snapshot.materials {
        let gamma_si = m.unit_weight * f.unit_weight_to_nm3;
        let rho_si = m.mass_density * f.density_to_kgm3;
        let effective_gamma = if gamma_si > 0.0 && gamma_si.is_finite() {
            gamma_si
        } else if rho_si > 0.0 && rho_si.is_finite() {
            rho_si * 9.80665
        } else {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(m.name.clone()),
                name: Some(m.name.clone()),
                reason: format!(
                    "SAP2000 material '{}' has zero unit_weight and zero mass_density; mapped with minimal positive unit_weight=1e-6 N/m³ (blocks Level 7 self-weight checks).",
                    m.name
                ),
                blocking_for_level7: true,
            });
            1.0e-6
        };

        if m.sym_type == 0 {
            let e_si = m.e.unwrap_or(0.0) * f.stress_to_pa;
            let nu = m.nu.unwrap_or(0.0);
            let g_si = m.g.map(|gv| StressPa::new(gv * f.stress_to_pa));
            let poisson = PoissonRatio::try_new(nu).map_err(|e| {
                format!(
                    "Invalid Poisson's ratio {} on SAP2000 material '{}': {e}",
                    nu, m.name
                )
            })?;
            let id = iso_id;
            iso_id += 1;
            name_map.materials.insert(m.name.clone(), id);
            mat_ref_by_name.insert(m.name.clone(), MaterialReference::Isotropic(id));
            materials.push(StructuralMaterial {
                id,
                name: m.name.clone(),
                category: map_sap_mat_category(&m.mat_type),
                elastic_modulus: StressPa::new(e_si),
                shear_modulus: g_si,
                poisson_ratio: poisson,
                unit_weight: SpecificWeightNM3::new(effective_gamma),
                density: (rho_si > 0.0 && rho_si.is_finite()).then(|| DensityKgM3::new(rho_si)),
                thermal_expansion_coefficient: m.alpha.map(ThermalExpansionPerK::new),
                yield_strength: None,
                ultimate_strength: None,
                comment: Some(format!("SAP2000 MatType={}", m.mat_type)),
            });
        } else if m.sym_type == 1 {
            let eo = m
                .e_ortho
                .ok_or_else(|| format!("Orthotropic material '{}' missing e_ortho", m.name))?;
            let nuo = m
                .nu_ortho
                .ok_or_else(|| format!("Orthotropic material '{}' missing nu_ortho", m.name))?;
            // Preserve compliance when translating from CSI -Uij/Ej to SI -nuij/Ei.
            let nu12 =
                FiniteFactor::try_new(nuo[0] * (eo[0] / eo[1])).map_err(|e| e.to_string())?;
            let nu13 =
                FiniteFactor::try_new(nuo[1] * (eo[0] / eo[2])).map_err(|e| e.to_string())?;
            let nu23 =
                FiniteFactor::try_new(nuo[2] * (eo[1] / eo[2])).map_err(|e| e.to_string())?;
            let go = m
                .g_ortho
                .ok_or_else(|| format!("Orthotropic material '{}' missing g_ortho", m.name))?;
            let id = ortho_id;
            ortho_id += 1;
            name_map.orthotropic_materials.insert(m.name.clone(), id);
            mat_ref_by_name.insert(m.name.clone(), MaterialReference::Orthotropic(id));
            ortho_materials.push(StructuralOrthotropicMaterial {
                id,
                name: m.name.clone(),
                category: map_sap_mat_category(&m.mat_type),
                e1: StressPa::new(eo[0] * f.stress_to_pa),
                e2: StressPa::new(eo[1] * f.stress_to_pa),
                e3: Some(StressPa::new(eo[2] * f.stress_to_pa)),
                g12: StressPa::new(go[0] * f.stress_to_pa),
                g13: Some(StressPa::new(go[1] * f.stress_to_pa)),
                g23: Some(StressPa::new(go[2] * f.stress_to_pa)),
                nu12,
                nu13: Some(nu13),
                nu23: Some(nu23),
                unit_weight: SpecificWeightNM3::new(effective_gamma),
                density: (rho_si > 0.0 && rho_si.is_finite()).then(|| DensityKgM3::new(rho_si)),
                fiber_axis_convention: Default::default(),
                parallel_strength: None,
                perpendicular_strength: None,
                shear_strength: None,
                provenance: Some(InputProvenanceStatus::Unknown),
                property_provenance: None,
                comment: Some("Imported from SAP2000 OAPI (lab provenance unknown)".to_string()),
            });
        }
    }

    // 2. Frame Sections
    let mut cross_sections = Vec::new();
    let mut frame_sec_id: u32 = 1;
    for sec in &snapshot.frame_sections {
        if matches!(sec.prop_type.as_str(), "SD" | "Variable" | "Auto") {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(sec.name.clone()),
                name: Some(sec.name.clone()),
                reason: format!(
                    "Frame section '{}' has SAP2000 PropType '{}' which requires manual engineering verification.",
                    sec.name, sec.prop_type
                ),
                blocking_for_level7: true,
            });
        }

        let mat_id = match sec
            .material_name
            .as_ref()
            .and_then(|mn| mat_ref_by_name.get(mn))
        {
            Some(MaterialReference::Isotropic(id)) => *id,
            _ => {
                unsupported.push(UnsupportedEntityNotice {
                    kind: UnsupportedEntityKind::Other,
                    entity_id: Some(sec.name.clone()),
                    name: Some(sec.name.clone()),
                    reason: format!(
                        "Frame section '{}' material '{}' could not be resolved to an isotropic StructuralMaterial.",
                        sec.name,
                        sec.material_name.as_deref().unwrap_or("<missing>")
                    ),
                    blocking_for_level7: true,
                });
                continue;
            }
        };

        let id = frame_sec_id;
        frame_sec_id += 1;
        name_map.frame_sections.insert(sec.name.clone(), id);
        cross_sections.push(StructuralCrossSection {
            id,
            name: sec.name.clone(),
            shape_type: sec.prop_type.clone(),
            material_id: mat_id,
            area: AreaM2::new(sec.area * f.area_to_m2),
            shear_area_y: (sec.as2 > 0.0).then(|| AreaM2::new(sec.as2 * f.area_to_m2)),
            shear_area_z: (sec.as3 > 0.0).then(|| AreaM2::new(sec.as3 * f.area_to_m2)),
            // SAP2000 major bending axis is local 3 (I33), minor is local 2 (I22) -> CEMP Iy / Iz
            moment_of_inertia_y: SecondMomentOfAreaM4::new(sec.i33 * f.i4_to_m4),
            moment_of_inertia_z: SecondMomentOfAreaM4::new(sec.i22 * f.i4_to_m4),
            torsion_constant: SecondMomentOfAreaM4::new(sec.torsion * f.i4_to_m4),
            comment: sec.material_name.clone(),
        });
    }

    // 3. Area Sections -> StructuralSurfaceThickness
    let mut surface_thicknesses = Vec::new();
    let mut area_sec_stiffness: BTreeMap<String, SurfaceStiffnessType> = BTreeMap::new();
    let mut area_sec_id: u32 = 1;
    for asec in &snapshot.area_sections {
        let Some(mat_ref) = mat_ref_by_name.get(&asec.material_name).copied() else {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Surface2D,
                entity_id: Some(asec.name.clone()),
                name: Some(asec.name.clone()),
                reason: format!(
                    "Area section '{}' references unmapped material '{}'.",
                    asec.name, asec.material_name
                ),
                blocking_for_level7: true,
            });
            continue;
        };

        let stiffness = match asec.shell_type_code {
            1 | 2 => SurfaceStiffnessType::Standard,
            3 | 4 => SurfaceStiffnessType::PlateBending,
            5 => SurfaceStiffnessType::Membrane,
            other => {
                unsupported.push(UnsupportedEntityNotice {
                    kind: UnsupportedEntityKind::Surface2D,
                    entity_id: Some(asec.name.clone()),
                    name: Some(asec.name.clone()),
                    reason: format!(
                        "Area section '{}' uses SAP2000 ShellType code {} (layered/custom shell not directly represented).",
                        asec.name, other
                    ),
                    blocking_for_level7: true,
                });
                SurfaceStiffnessType::Other
            }
        };

        if (asec.thickness - asec.bending_thickness).abs() > 1.0e-9 {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Surface2D,
                entity_id: Some(asec.name.clone()),
                name: Some(asec.name.clone()),
                reason: format!(
                    "Area section '{}' has distinct membrane ({}) and bending ({}) thicknesses; mapped membrane thickness only.",
                    asec.name, asec.thickness, asec.bending_thickness
                ),
                blocking_for_level7: false,
            });
        }

        let id = area_sec_id;
        area_sec_id += 1;
        name_map.area_sections.insert(asec.name.clone(), id);
        area_sec_stiffness.insert(asec.name.clone(), stiffness);
        surface_thicknesses.push(StructuralSurfaceThickness {
            id,
            name: asec.name.clone(),
            thickness: LengthMeter::new(asec.thickness * f.length_to_m),
            material: mat_ref,
            orthotropic_rotation_rad: AngleRad::new(asec.mat_angle_deg.to_radians()),
            provenance: Some(InputProvenanceStatus::Unknown),
            comment: Some(format!("SAP2000 ShellType={}", asec.shell_type_code)),
        });
    }

    // 4. Joints -> StructuralNode + StructuralNodalSupport + StructuralNodalMass
    let mut nodes = Vec::with_capacity(snapshot.joints.len());
    let mut supports = Vec::new();
    let mut nodal_masses = Vec::new();
    let mut support_id: u32 = 1;
    let mut nodal_mass_id: u32 = 1;
    for (idx, j) in snapshot.joints.iter().enumerate() {
        let id = (idx + 1) as u32;
        name_map.joints.insert(j.name.clone(), id);

        let has_restraint = j.restraint.iter().any(|&r| r);
        let has_spring = j.spring.iter().any(|&k| k > 0.0);
        let mut assigned_support_id = None;
        if has_restraint || has_spring {
            if j.local_axes_advanced || j.local_axes_deg.iter().any(|&a| a.abs() > 1.0e-6) {
                unsupported.push(UnsupportedEntityNotice {
                    kind: UnsupportedEntityKind::Other,
                    entity_id: Some(j.name.clone()),
                    name: Some(j.name.clone()),
                    reason: format!(
                        "Joint '{}' has rotated local axes {:?} with restraints/springs; mapped in global DOF slots.",
                        j.name, j.local_axes_deg
                    ),
                    blocking_for_level7: true,
                });
            }
            let sid = support_id;
            support_id += 1;
            assigned_support_id = Some(sid);
            supports.push(StructuralNodalSupport {
                id: sid,
                node_ids: vec![id],
                translation_x: map_trans_dof(j.restraint[0], j.spring[0], f.trans_stiffness_to_nm),
                translation_y: map_trans_dof(j.restraint[1], j.spring[1], f.trans_stiffness_to_nm),
                translation_z: map_trans_dof(j.restraint[2], j.spring[2], f.trans_stiffness_to_nm),
                rotation_x: map_rot_dof(j.restraint[3], j.spring[3], f.rot_stiffness_to_nm_rad),
                rotation_y: map_rot_dof(j.restraint[4], j.spring[4], f.rot_stiffness_to_nm_rad),
                rotation_z: map_rot_dof(j.restraint[5], j.spring[5], f.rot_stiffness_to_nm_rad),
                comment: Some(format!("SAP2000 Joint '{}'", j.name)),
            });
        }

        if j.mass.iter().any(|&m| m > 0.0 && m.is_finite()) {
            let m_id = nodal_mass_id;
            nodal_mass_id += 1;
            nodal_masses.push(StructuralNodalMass {
                id: m_id,
                name: format!("MASS_{}", j.name),
                node_id: id,
                mass_x: MassKg::new(j.mass[0].max(0.0) * f.mass_to_kg),
                mass_y: MassKg::new(j.mass[1].max(0.0) * f.mass_to_kg),
                mass_z: MassKg::new(j.mass[2].max(0.0) * f.mass_to_kg),
                inertia_xx_kg_m2: (j.mass[3] > 0.0 && j.mass[3].is_finite())
                    .then(|| RotationalInertiaKgM2::new(j.mass[3] * f.rot_stiffness_to_nm_rad)),
                inertia_yy_kg_m2: (j.mass[4] > 0.0 && j.mass[4].is_finite())
                    .then(|| RotationalInertiaKgM2::new(j.mass[4] * f.rot_stiffness_to_nm_rad)),
                inertia_zz_kg_m2: (j.mass[5] > 0.0 && j.mass[5].is_finite())
                    .then(|| RotationalInertiaKgM2::new(j.mass[5] * f.rot_stiffness_to_nm_rad)),
                provenance: InputProvenanceStatus::Unknown,
                comment: Some(format!("Imported from SAP2000 Joint '{}' mass", j.name)),
            });
        }

        nodes.push(StructuralNode {
            id,
            x: LengthMeter::new(j.x * f.length_to_m),
            y: LengthMeter::new(j.y * f.length_to_m),
            z: LengthMeter::new(j.z * f.length_to_m),
            support_id: assigned_support_id,
            comment: Some(format!("SAP2000 Joint '{}'", j.name)),
        });
    }

    // 5. Frames -> StructuralLine + StructuralMember + StructuralMemberHinge
    let mut lines = Vec::new();
    let mut members = Vec::new();
    let mut hinges = Vec::new();
    let mut line_id: u32 = 1;
    let mut member_id: u32 = 1;
    let mut hinge_id: u32 = 1;

    for fr in &snapshot.frames {
        let Some(&n1) = name_map.joints.get(&fr.point1) else {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(fr.name.clone()),
                name: Some(fr.name.clone()),
                reason: format!("Frame '{}' missing start joint '{}'.", fr.name, fr.point1),
                blocking_for_level7: true,
            });
            continue;
        };
        let Some(&n2) = name_map.joints.get(&fr.point2) else {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(fr.name.clone()),
                name: Some(fr.name.clone()),
                reason: format!("Frame '{}' missing end joint '{}'.", fr.name, fr.point2),
                blocking_for_level7: true,
            });
            continue;
        };
        let Some(&sec_id) = name_map.frame_sections.get(&fr.section_name) else {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Other,
                entity_id: Some(fr.name.clone()),
                name: Some(fr.name.clone()),
                reason: format!(
                    "Frame '{}' references unmapped section '{}'.",
                    fr.name, fr.section_name
                ),
                blocking_for_level7: true,
            });
            continue;
        };

        let lid = line_id;
        line_id += 1;
        lines.push(StructuralLine {
            id: lid,
            line_type: LineType::Line,
            node_ids: vec![n1, n2],
            comment: Some(format!("SAP2000 Frame '{}'", fr.name)),
        });

        let start_hinge_id = if fr.release_i.iter().any(|&r| r) {
            let hid = hinge_id;
            hinge_id += 1;
            hinges.push(StructuralMemberHinge {
                id: hid,
                axial_x: map_release_trans(
                    fr.release_i[0],
                    fr.release_start_stiffness[0],
                    f.trans_stiffness_to_nm,
                ),
                shear_y: map_release_trans(
                    fr.release_i[1],
                    fr.release_start_stiffness[1],
                    f.trans_stiffness_to_nm,
                ),
                shear_z: map_release_trans(
                    fr.release_i[2],
                    fr.release_start_stiffness[2],
                    f.trans_stiffness_to_nm,
                ),
                torsion_x: map_release_rot(
                    fr.release_i[3],
                    fr.release_start_stiffness[3],
                    f.rot_stiffness_to_nm_rad,
                ),
                bending_y: map_release_rot(
                    fr.release_i[4],
                    fr.release_start_stiffness[4],
                    f.rot_stiffness_to_nm_rad,
                ),
                bending_z: map_release_rot(
                    fr.release_i[5],
                    fr.release_start_stiffness[5],
                    f.rot_stiffness_to_nm_rad,
                ),
                comment: Some(format!("SAP2000 Frame '{}' I-End Release", fr.name)),
            });
            Some(hid)
        } else {
            None
        };

        let end_hinge_id = if fr.release_j.iter().any(|&r| r) {
            let hid = hinge_id;
            hinge_id += 1;
            hinges.push(StructuralMemberHinge {
                id: hid,
                axial_x: map_release_trans(
                    fr.release_j[0],
                    fr.release_end_stiffness[0],
                    f.trans_stiffness_to_nm,
                ),
                shear_y: map_release_trans(
                    fr.release_j[1],
                    fr.release_end_stiffness[1],
                    f.trans_stiffness_to_nm,
                ),
                shear_z: map_release_trans(
                    fr.release_j[2],
                    fr.release_end_stiffness[2],
                    f.trans_stiffness_to_nm,
                ),
                torsion_x: map_release_rot(
                    fr.release_j[3],
                    fr.release_end_stiffness[3],
                    f.rot_stiffness_to_nm_rad,
                ),
                bending_y: map_release_rot(
                    fr.release_j[4],
                    fr.release_end_stiffness[4],
                    f.rot_stiffness_to_nm_rad,
                ),
                bending_z: map_release_rot(
                    fr.release_j[5],
                    fr.release_end_stiffness[5],
                    f.rot_stiffness_to_nm_rad,
                ),
                comment: Some(format!("SAP2000 Frame '{}' J-End Release", fr.name)),
            });
            Some(hid)
        } else {
            None
        };

        let mid = member_id;
        member_id += 1;
        name_map.frames.insert(fr.name.clone(), mid);
        let member_type = match fr.frame_type.as_deref().map(str::trim) {
            Some(ft) if ft.eq_ignore_ascii_case("column") => crate::MemberType::Column,
            Some(ft) if ft.eq_ignore_ascii_case("beam") => crate::MemberType::Beam,
            Some(ft) if ft.eq_ignore_ascii_case("brace") || ft.eq_ignore_ascii_case("truss") => {
                crate::MemberType::Truss
            }
            _ => {
                let n1 = name_map
                    .joints
                    .get(&fr.point1)
                    .and_then(|id| nodes.iter().find(|n| n.id == *id));
                let n2 = name_map
                    .joints
                    .get(&fr.point2)
                    .and_then(|id| nodes.iter().find(|n| n.id == *id));
                match (n1, n2) {
                    (Some(a), Some(b)) => {
                        let dz = (b.z.value() - a.z.value()).abs();
                        let dxy = (b.x.value() - a.x.value()).hypot(b.y.value() - a.y.value());
                        if dz > dxy {
                            crate::MemberType::Column
                        } else {
                            crate::MemberType::Beam
                        }
                    }
                    _ => crate::MemberType::Beam,
                }
            }
        };
        members.push(StructuralMember {
            id: mid,
            line_id: lid,
            member_type,
            section_id: sec_id,
            start_hinge_id,
            end_hinge_id,
            rotation_angle_rad: AngleRad::new(fr.local_axis_angle_deg.to_radians()),
            comment: Some(format!("SAP2000 Frame '{}'", fr.name)),
        });
    }

    // 6. Areas -> StructuralSurface
    let mut surfaces = Vec::new();
    let mut surf_id: u32 = 1;
    for ar in &snapshot.areas {
        let Some(&thick_id) = name_map.area_sections.get(&ar.property_name) else {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Surface2D,
                entity_id: Some(ar.name.clone()),
                name: Some(ar.name.clone()),
                reason: format!(
                    "Area '{}' references unmapped area property '{}'.",
                    ar.name, ar.property_name
                ),
                blocking_for_level7: true,
            });
            continue;
        };
        let mut b_nodes = Vec::with_capacity(ar.point_names.len());
        let mut missing_pt = false;
        for pn in &ar.point_names {
            if let Some(&nid) = name_map.joints.get(pn) {
                b_nodes.push(nid);
            } else {
                missing_pt = true;
                break;
            }
        }
        if missing_pt || b_nodes.len() < 3 {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::Surface2D,
                entity_id: Some(ar.name.clone()),
                name: Some(ar.name.clone()),
                reason: format!("Area '{}' has missing or <3 boundary joints.", ar.name),
                blocking_for_level7: true,
            });
            continue;
        }
        let sid = surf_id;
        surf_id += 1;
        name_map.areas.insert(ar.name.clone(), sid);
        surfaces.push(StructuralSurface {
            id: sid,
            name: ar.name.clone(),
            surface_type: area_sec_stiffness
                .get(&ar.property_name)
                .copied()
                .unwrap_or(SurfaceStiffnessType::Standard),
            classification: StructuralSurfaceClassification::Other,
            thickness_id: thick_id,
            boundary_node_ids: b_nodes,
            boundary_line_ids: Vec::new(),
            openings: Vec::new(),
            local_axes: StructuralSurfaceLocalAxes {
                explicit_x_axis: None,
                local_rotation_rad: AngleRad::new(ar.local_axis_angle_deg.to_radians()),
                normal_sense: Default::default(),
            },
            diaphragm_rigid_in_plane: false,
            planarity_tolerance_m: LengthMeter::new(1.0e-3),
            comment: Some(format!("SAP2000 Area '{}'", ar.name)),
        });
    }

    // 7. Load Patterns, Load Cases & Load Combinations
    let pattern_map: BTreeMap<&str, &Sap2000RawLoadPattern> = snapshot
        .load_patterns
        .iter()
        .map(|p| (p.name.as_str(), p))
        .collect();

    let mut load_cases = Vec::new();
    let mut lc_id: u32 = 1;
    for lc in &snapshot.load_cases {
        if lc.case_type != "LinearStatic" {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::DynamicAnalysis,
                entity_id: Some(lc.name.clone()),
                name: Some(lc.name.clone()),
                reason: format!(
                    "LoadCase '{}' has SAP2000 CaseType '{}' (non-LinearStatic cases are recorded in metadata and handled in SAP-6/SAP-8).",
                    lc.name, lc.case_type
                ),
                blocking_for_level7: false,
            });
            continue;
        }
        let pat = pattern_map.get(lc.name.as_str()).copied();
        let sw_mult = pat.map(|p| p.self_weight_multiplier).unwrap_or(0.0);
        let id = lc_id;
        lc_id += 1;
        name_map.load_cases.insert(lc.name.clone(), id);
        load_cases.push(StructuralLoadCase {
            id,
            name: lc.name.clone(),
            action_category: map_sap_load_category(&lc.name, pat.map(|p| p.pattern_type.as_str())),
            self_weight_active: sw_mult.abs() > 1.0e-9,
            self_weight_factor: [
                FiniteFactor::try_new(0.0).map_err(|e| e.to_string())?,
                FiniteFactor::try_new(0.0).map_err(|e| e.to_string())?,
                FiniteFactor::try_new(-sw_mult).map_err(|e| e.to_string())?,
            ],
            static_analysis_setting_id: None,
            comment: Some(format!("SAP2000 CaseType={}", lc.case_type)),
        });
    }

    let mut load_combinations = Vec::new();
    let mut combo_id: u32 = 1;
    for cb in &snapshot.load_combos {
        let mut items = Vec::new();
        for item in &cb.items {
            if item.cname_type == "LoadCase" {
                if let Some(&cid) = name_map.load_cases.get(&item.cname) {
                    items.push(LoadCombinationItem {
                        load_case_id: cid,
                        factor: FiniteFactor::try_new(item.scale_factor)
                            .map_err(|e| e.to_string())?,
                    });
                } else {
                    unsupported.push(UnsupportedEntityNotice {
                        kind: UnsupportedEntityKind::Other,
                        entity_id: Some(cb.name.clone()),
                        name: Some(cb.name.clone()),
                        reason: format!(
                            "LoadCombo '{}' references non-static or unmapped LoadCase '{}'.",
                            cb.name, item.cname
                        ),
                        blocking_for_level7: false,
                    });
                }
            } else {
                unsupported.push(UnsupportedEntityNotice {
                    kind: UnsupportedEntityKind::Other,
                    entity_id: Some(cb.name.clone()),
                    name: Some(cb.name.clone()),
                    reason: format!(
                        "LoadCombo '{}' contains nested '{}' item '{}'.",
                        cb.name, item.cname_type, item.cname
                    ),
                    blocking_for_level7: false,
                });
            }
        }
        if !items.is_empty() {
            let id = combo_id;
            combo_id += 1;
            name_map.load_combos.insert(cb.name.clone(), id);
            load_combinations.push(StructuralLoadCombination {
                id,
                name: cb.name.clone(),
                combination_type: CombinationType::Other,
                items,
                comment: Some(format!("SAP2000 ComboType={}", cb.combo_type_code)),
            });
        }
    }

    let base_name = std::path::Path::new(model_file_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("sap2000_model.sdb")
        .to_string();

    let extended_model = ExtendedStructuralModel {
        base: StructuralModel {
            metadata: StructuralModelMetadata {
                model_name: base_name.clone(),
                model_id: None,
                unit_system: "MetricSI".to_string(),
                coordinate_system: "cartesian_z_up".to_string(),
                gravity_direction: [0.0, 0.0, -1.0],
                software_source: Some(
                    software_version_hint
                        .map(|v| format!("CSI SAP2000 {v}"))
                        .unwrap_or_else(|| "CSI SAP2000".to_string()),
                ),
                comment: Some(format!("SAP2000 CoordSystem={}", snapshot.coord_system)),
            },
            nodes,
            lines,
            members,
            materials,
            cross_sections,
            nodal_supports: supports,
            member_hinges: hinges,
            load_cases,
            load_combinations,
            static_analysis_settings: Vec::new(),
            nodal_forces: Vec::new(),
            nodal_moments: Vec::new(),
            member_loads: Vec::new(),
        },
        orthotropic_materials: ortho_materials,
        surface_thicknesses,
        surfaces,
        nodal_masses,
        ..Default::default()
    };

    extended_model
        .validate()
        .map_err(|e| format!("Mapped SAP2000 ExtendedStructuralModel failed validation: {e}"))?;

    let sap2000_metadata = Sap2000ModelMetadata {
        schema_version: SAP2000_EXTENSIONS_SCHEMA_VERSION.to_string(),
        model_file_name: base_name,
        sap2000_version_hint: software_version_hint.map(ToString::to_string),
        unit_preset,
        load_patterns: snapshot
            .load_patterns
            .iter()
            .map(|p| Sap2000LoadPatternRef {
                name: p.name.clone(),
                pattern_type: p.pattern_type.clone(),
                self_weight_multiplier_milli: (p.self_weight_multiplier * 1000.0).round() as i64,
            })
            .collect(),
        load_combos: snapshot
            .load_combos
            .iter()
            .map(|c| Sap2000LoadComboRef {
                name: c.name.clone(),
                combo_type: format!("type_{}", c.combo_type_code),
                case_names: c.items.iter().map(|i| i.cname.clone()).collect(),
            })
            .collect(),
        is_mock_data,
    };
    sap2000_metadata
        .validate()
        .map_err(|e| format!("Mapped Sap2000ModelMetadata failed validation: {e}"))?;

    Ok(Sap2000MappedModel {
        extended_model,
        sap2000_metadata,
        name_map,
        unsupported_entities: unsupported,
        database_tables_cross_check: snapshot.database_tables_cross_check.clone(),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawJointDisplRow {
    pub joint_name: String,
    pub load_case: String,
    #[serde(default)]
    pub step_type: Option<String>,
    #[serde(default)]
    pub step_num: f64,
    pub u1: f64,
    pub u2: f64,
    pub u3: f64,
    #[serde(default)]
    pub r1: f64,
    #[serde(default)]
    pub r2: f64,
    #[serde(default)]
    pub r3: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawJointReactRow {
    pub joint_name: String,
    pub load_case: String,
    #[serde(default)]
    pub step_type: Option<String>,
    #[serde(default)]
    pub step_num: f64,
    pub f1: f64,
    pub f2: f64,
    pub f3: f64,
    #[serde(default)]
    pub m1: f64,
    #[serde(default)]
    pub m2: f64,
    #[serde(default)]
    pub m3: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawBaseReactRow {
    pub load_case: String,
    #[serde(default)]
    pub step_type: Option<String>,
    #[serde(default)]
    pub step_num: f64,
    pub fx: f64,
    pub fy: f64,
    pub fz: f64,
    #[serde(default)]
    pub mx: f64,
    #[serde(default)]
    pub my: f64,
    #[serde(default)]
    pub mz: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawFrameForceRow {
    pub frame_name: String,
    pub station: f64,
    pub load_case: String,
    #[serde(default)]
    pub step_type: Option<String>,
    #[serde(default)]
    pub step_num: f64,
    pub p: f64,
    pub v2: f64,
    pub v3: f64,
    #[serde(default)]
    pub t: f64,
    #[serde(default)]
    pub m2: f64,
    #[serde(default)]
    pub m3: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawAreaForceShellRow {
    pub area_name: String,
    pub point_elm: String,
    pub load_case: String,
    #[serde(default)]
    pub step_type: Option<String>,
    #[serde(default)]
    pub step_num: f64,
    pub f11: f64,
    pub f22: f64,
    pub f12: f64,
    pub m11: f64,
    pub m22: f64,
    pub m12: f64,
    #[serde(default)]
    pub v13: f64,
    #[serde(default)]
    pub v23: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawModalPeriodRow {
    pub load_case: String,
    pub mode_num: i32,
    pub period_s: f64,
    pub frequency_hz: f64,
    pub circ_freq_rad_s: f64,
    pub eigen_value: f64,
    pub ux: f64,
    pub uy: f64,
    pub uz: f64,
    pub sum_ux: f64,
    pub sum_uy: f64,
    pub sum_uz: f64,
    pub rx: f64,
    pub ry: f64,
    pub rz: f64,
    pub sum_rx: f64,
    pub sum_ry: f64,
    pub sum_rz: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawModeShapeRow {
    pub load_case: String,
    pub mode_num: i32,
    pub joint_name: String,
    pub u1: f64,
    pub u2: f64,
    pub u3: f64,
    #[serde(default)]
    pub r1: f64,
    #[serde(default)]
    pub r2: f64,
    #[serde(default)]
    pub r3: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawJointAccAbsRow {
    pub joint_name: String,
    pub load_case: String,
    #[serde(default)]
    pub step_type: Option<String>,
    #[serde(default)]
    pub step_num: f64,
    pub u1: f64,
    pub u2: f64,
    pub u3: f64,
    #[serde(default)]
    pub r1: f64,
    #[serde(default)]
    pub r2: f64,
    #[serde(default)]
    pub r3: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawResultsSnapshot {
    pub model_file: String,
    pub present_eunits_code: i32,
    #[serde(default)]
    pub program_version: Option<String>,
    #[serde(default)]
    pub oapi_version: Option<f64>,
    #[serde(default)]
    pub joint_displ_rows: Vec<Sap2000RawJointDisplRow>,
    #[serde(default)]
    pub joint_react_rows: Vec<Sap2000RawJointReactRow>,
    #[serde(default)]
    pub base_react_rows: Vec<Sap2000RawBaseReactRow>,
    #[serde(default)]
    pub frame_force_rows: Vec<Sap2000RawFrameForceRow>,
    #[serde(default)]
    pub area_force_rows: Vec<Sap2000RawAreaForceShellRow>,
    #[serde(default)]
    pub modal_period_rows: Vec<Sap2000RawModalPeriodRow>,
    #[serde(default)]
    pub mode_shape_rows: Vec<Sap2000RawModeShapeRow>,
    #[serde(default)]
    pub joint_acc_abs_rows: Vec<Sap2000RawJointAccAbsRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000SiBaseReaction {
    pub loading: String,
    pub fx: ForceN,
    pub fy: ForceN,
    pub fz: ForceN,
    pub mx: MomentNm,
    pub my: MomentNm,
    pub mz: MomentNm,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000MappedResults {
    pub result_bundle: StructuralResultBundle,
    pub result_bundle_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_result_bundle: Option<StructuralDynamicResultBundle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_result_bundle_sha256: Option<String>,
    pub reaction_convention: SupportReactionConvention,
    pub base_reactions_si: Vec<Sap2000SiBaseReaction>,
}

fn resolve_or_assign_id(map: &mut BTreeMap<String, u32>, name: &str, next_id: &mut u32) -> u32 {
    if let Some(&id) = map.get(name) {
        return id;
    }
    if let Ok(parsed) = name.trim().parse::<u32>() {
        if parsed > 0 && !map.values().any(|&v| v == parsed) {
            map.insert(name.to_string(), parsed);
            *next_id = (*next_id).max(parsed + 1);
            return parsed;
        }
    }
    while map.values().any(|&v| v == *next_id) {
        *next_id += 1;
    }
    let assigned = *next_id;
    *next_id += 1;
    map.insert(name.to_string(), assigned);
    assigned
}

fn row_step_tag(step_type: Option<&str>, step_num: f64) -> Option<String> {
    match step_type.map(str::trim).filter(|s| !s.is_empty()) {
        Some(st) if step_num != 0.0 => Some(format!("{st}#{step_num}")),
        Some(st) => Some(st.to_string()),
        None if step_num != 0.0 => Some(format!("step#{step_num}")),
        None => None,
    }
}

/// Converts raw SAP2000 OAPI static & modal results into validated canonical SI
/// [`StructuralResultBundle`] and optional [`StructuralDynamicResultBundle`].
pub fn map_sap2000_results_to_bundles(
    raw: &Sap2000RawResultsSnapshot,
    name_map: Option<&Sap2000NameMap>,
    project_id: Option<String>,
    project_revision: Option<u64>,
    model_sha256: Option<String>,
) -> Result<Sap2000MappedResults, String> {
    let preset =
        Sap2000UnitPreset::from_sap2000_eunits_code(raw.present_eunits_code).ok_or_else(|| {
            format!(
                "Unsupported SAP2000 eUnits code '{}'",
                raw.present_eunits_code
            )
        })?;
    let f = preset.si_factors();
    let moment_to_nm = f.force_to_n * f.length_to_m;
    let force_per_len_to_nm = f.force_to_n / f.length_to_m;
    let moment_per_len_to_nmm = f.force_to_n;

    let mut local_map = name_map.cloned().unwrap_or_default();
    let mut next_joint_id = local_map.joints.values().copied().max().unwrap_or(0) + 1;
    let mut next_frame_id = local_map.frames.values().copied().max().unwrap_or(0) + 1;
    let mut next_area_id = local_map.areas.values().copied().max().unwrap_or(0) + 1;

    let mut loading_names = std::collections::BTreeSet::new();

    let mut nodal_displacements = Vec::with_capacity(raw.joint_displ_rows.len());
    for r in &raw.joint_displ_rows {
        let node_id =
            resolve_or_assign_id(&mut local_map.joints, &r.joint_name, &mut next_joint_id);
        loading_names.insert(r.load_case.clone());
        nodal_displacements.push(StructuralNodalDisplacement {
            loading: r.load_case.clone(),
            node_id,
            u_x: LengthMeter::new(r.u1 * f.length_to_m),
            u_y: LengthMeter::new(r.u2 * f.length_to_m),
            u_z: LengthMeter::new(r.u3 * f.length_to_m),
            phi_x: AngleRad::new(r.r1),
            phi_y: AngleRad::new(r.r2),
            phi_z: AngleRad::new(r.r3),
            coordinate_system: "GLOBAL".to_string(),
            tag: row_step_tag(r.step_type.as_deref(), r.step_num),
        });
    }

    let mut support_reactions = Vec::with_capacity(raw.joint_react_rows.len());
    for r in &raw.joint_react_rows {
        let node_id =
            resolve_or_assign_id(&mut local_map.joints, &r.joint_name, &mut next_joint_id);
        loading_names.insert(r.load_case.clone());
        let tag = row_step_tag(r.step_type.as_deref(), r.step_num);
        support_reactions.push(StructuralSupportReaction {
            loading: r.load_case.clone(),
            node_id,
            r_x: ForceN::new(r.f1 * f.force_to_n),
            r_y: ForceN::new(r.f2 * f.force_to_n),
            r_z: ForceN::new(r.f3 * f.force_to_n),
            m_x: MomentNm::new(r.m1 * moment_to_nm),
            m_y: MomentNm::new(r.m2 * moment_to_nm),
            m_z: MomentNm::new(r.m3 * moment_to_nm),
            coordinate_system: "GLOBAL".to_string(),
            tag,
        });
    }

    let mut station_counter: BTreeMap<(String, u32), usize> = BTreeMap::new();
    let mut member_internal_forces = Vec::with_capacity(raw.frame_force_rows.len());
    for r in &raw.frame_force_rows {
        let member_id =
            resolve_or_assign_id(&mut local_map.frames, &r.frame_name, &mut next_frame_id);
        loading_names.insert(r.load_case.clone());
        let entry = station_counter
            .entry((r.load_case.clone(), member_id))
            .or_insert(0);
        let station_index = *entry;
        *entry += 1;
        member_internal_forces.push(StructuralMemberInternalForce {
            loading: r.load_case.clone(),
            member_id,
            station_index,
            location_x: LengthMeter::new(r.station * f.length_to_m),
            n: ForceN::new(r.p * f.force_to_n),
            v_y: ForceN::new(r.v2 * f.force_to_n),
            v_z: ForceN::new(r.v3 * f.force_to_n),
            m_t: Some(MomentNm::new(r.t * moment_to_nm)),
            m_y: MomentNm::new(r.m3 * moment_to_nm),
            m_z: MomentNm::new(r.m2 * moment_to_nm),
            axes_system: "SAP2000_LOCAL_123_TO_CEMP_XYZ".to_string(),
            tag: row_step_tag(r.step_type.as_deref(), r.step_num),
        });
    }

    let mut surface_point_seen: BTreeMap<(String, u32, u32), usize> = BTreeMap::new();
    let mut surface_internal_forces = Vec::with_capacity(raw.area_force_rows.len());
    for r in &raw.area_force_rows {
        let surface_id =
            resolve_or_assign_id(&mut local_map.areas, &r.area_name, &mut next_area_id);
        let point_id =
            resolve_or_assign_id(&mut local_map.joints, &r.point_elm, &mut next_joint_id);
        loading_names.insert(r.load_case.clone());
        let occ = surface_point_seen
            .entry((r.load_case.clone(), surface_id, point_id))
            .or_insert(0);
        *occ += 1;
        let tag = match (row_step_tag(r.step_type.as_deref(), r.step_num), *occ) {
            (Some(t), 1) => Some(t),
            (Some(t), n) => Some(format!("{t}:occ{n}")),
            (None, 1) => None,
            (None, n) => Some(format!("occ{n}")),
        };
        surface_internal_forces.push(StructuralSurfaceInternalForce {
            loading: r.load_case.clone(),
            surface_id,
            point_id,
            x: None,
            y: None,
            z: None,
            m_x: MomentPerLengthNmM::new(r.m11 * moment_per_len_to_nmm),
            m_y: MomentPerLengthNmM::new(r.m22 * moment_per_len_to_nmm),
            m_xy: MomentPerLengthNmM::new(r.m12 * moment_per_len_to_nmm),
            n_x: ForcePerLengthNM::new(r.f11 * force_per_len_to_nm),
            n_y: ForcePerLengthNM::new(r.f22 * force_per_len_to_nm),
            n_xy: ForcePerLengthNM::new(r.f12 * force_per_len_to_nm),
            v_x: Some(ForcePerLengthNM::new(r.v13 * force_per_len_to_nm)),
            v_y: Some(ForcePerLengthNM::new(r.v23 * force_per_len_to_nm)),
            axes_system: "SAP2000_SHELL_LOCAL_12".to_string(),
            tag,
        });
    }

    let base_reactions_si = raw
        .base_react_rows
        .iter()
        .map(|r| Sap2000SiBaseReaction {
            loading: r.load_case.clone(),
            fx: ForceN::new(r.fx * f.force_to_n),
            fy: ForceN::new(r.fy * f.force_to_n),
            fz: ForceN::new(r.fz * f.force_to_n),
            mx: MomentNm::new(r.mx * moment_to_nm),
            my: MomentNm::new(r.my * moment_to_nm),
            mz: MomentNm::new(r.mz * moment_to_nm),
        })
        .collect();

    let model_name = std::path::Path::new(&raw.model_file)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("sap2000_model.sdb")
        .to_string();

    let source = StructuralResultSource {
        application: "CSI SAP2000".to_string(),
        application_version: raw.program_version.clone(),
        api_version: raw.oapi_version.map(|v| format!("{v:.3}")),
        model_name,
        model_id: model_sha256.clone(),
        extraction_timestamp_utc: None,
    };

    let loading_catalog: Vec<StructuralLoadingMetadata> = loading_names
        .iter()
        .map(|name| StructuralLoadingMetadata {
            loading: name.clone(),
            loading_type: Some(if local_map.load_combos.contains_key(name) {
                "load_combination".to_string()
            } else {
                "load_case".to_string()
            }),
            loading_id: local_map
                .load_cases
                .get(name)
                .or_else(|| local_map.load_combos.get(name))
                .copied(),
            loading_name: Some(name.clone()),
        })
        .collect();

    let mut unit_metadata = BTreeMap::new();
    let unit_label = serde_json::to_value(preset)
        .ok()
        .and_then(|v| v.as_str().map(ToString::to_string))
        .unwrap_or_else(|| format!("eUnits({})", raw.present_eunits_code));
    unit_metadata.insert(
        "sap2000_oapi".to_string(),
        vec![
            RawResultUnitMetadata {
                column_id: "length".to_string(),
                raw_unit: Some(unit_label.clone()),
                unit_source: "sap2000_oapi_present_eunits".to_string(),
            },
            RawResultUnitMetadata {
                column_id: "force".to_string(),
                raw_unit: Some(unit_label),
                unit_source: "sap2000_oapi_present_eunits".to_string(),
            },
        ],
    );

    let result_set = StructuralResultSet {
        schema_version: STRUCTURAL_RESULTS_SCHEMA_VERSION.to_string(),
        source: source.clone(),
        nodal_displacements,
        support_reactions,
        member_internal_forces,
        surface_internal_forces,
        loading_catalog,
        unit_metadata,
        warnings: Vec::new(),
    };
    let result_bundle =
        StructuralResultBundle::build_si(result_set, project_id.clone(), project_revision)
            .map_err(|e| format!("Failed to build SI StructuralResultBundle: {e}"))?;
    result_bundle
        .validate()
        .map_err(|e| format!("SAP2000 StructuralResultBundle validation failed: {e}"))?;
    let result_bundle_sha256 = result_bundle
        .canonical_sha256()
        .map_err(|e| format!("Failed to compute canonical StructuralResultBundle SHA-256: {e}"))?;

    let is_th_step_type = |st: Option<&str>| -> bool {
        st.is_some_and(|s| s.eq_ignore_ascii_case("Time") || s.eq_ignore_ascii_case("StepByStep"))
    };
    let has_th_steps = raw
        .joint_displ_rows
        .iter()
        .any(|r| is_th_step_type(r.step_type.as_deref()))
        || raw
            .joint_acc_abs_rows
            .iter()
            .any(|r| is_th_step_type(r.step_type.as_deref()));

    let (dynamic_result_bundle, dynamic_result_bundle_sha256) = if !raw.modal_period_rows.is_empty()
        || has_th_steps
    {
        let modal_results = if !raw.modal_period_rows.is_empty() {
            let modes: Vec<StructuralModalModeResult> = raw
                .modal_period_rows
                .iter()
                .map(|m| StructuralModalModeResult {
                    modal_setting_id: 1,
                    mode_number: m.mode_num.max(1) as u32,
                    frequency: FrequencyHz::new(m.frequency_hz),
                    period: TimeS::new(m.period_s),
                    angular_frequency: AngularFrequencyRadS::new(m.circ_freq_rad_s),
                    effective_mass_factor_x: m.ux,
                    effective_mass_factor_y: m.uy,
                    effective_mass_factor_z: m.uz,
                    cumulative_mass_factor_x: m.sum_ux,
                    cumulative_mass_factor_y: m.sum_uy,
                    cumulative_mass_factor_z: m.sum_uz,
                })
                .collect();

            let mode_shapes: Vec<StructuralModalModeShapeNode> = raw
                .mode_shape_rows
                .iter()
                .map(|ms| {
                    let node_id = resolve_or_assign_id(
                        &mut local_map.joints,
                        &ms.joint_name,
                        &mut next_joint_id,
                    );
                    StructuralModalModeShapeNode {
                        mode_number: ms.mode_num.max(1) as u32,
                        node_id,
                        u_x: LengthMeter::new(ms.u1 * f.length_to_m),
                        u_y: LengthMeter::new(ms.u2 * f.length_to_m),
                        u_z: LengthMeter::new(ms.u3 * f.length_to_m),
                        phi_x: Some(AngleRad::new(ms.r1)),
                        phi_y: Some(AngleRad::new(ms.r2)),
                        phi_z: Some(AngleRad::new(ms.r3)),
                    }
                })
                .collect();

            vec![StructuralModalResultSet {
                modal_setting_id: 1,
                total_participating_mass_x: None,
                total_participating_mass_y: None,
                total_participating_mass_z: None,
                modes,
                mode_shapes,
            }]
        } else {
            Vec::new()
        };

        let mut time_history_results = Vec::new();
        if has_th_steps {
            let mut th_case_ids: BTreeMap<String, u32> = BTreeMap::new();
            let mut next_th_id = local_map.load_cases.values().copied().max().unwrap_or(0) + 1;
            let mut acc_by_key: BTreeMap<(String, u32, i64), (f64, f64, f64)> = BTreeMap::new();
            for ar in &raw.joint_acc_abs_rows {
                if !is_th_step_type(ar.step_type.as_deref()) {
                    continue;
                }
                let nid =
                    resolve_or_assign_id(&mut local_map.joints, &ar.joint_name, &mut next_joint_id);
                let t_key = (ar.step_num * 1_000_000.0).round() as i64;
                acc_by_key.insert(
                    (ar.load_case.clone(), nid, t_key),
                    (
                        ar.u1 * f.length_to_m,
                        ar.u2 * f.length_to_m,
                        ar.u3 * f.length_to_m,
                    ),
                );
            }

            let mut series_by_case_node: BTreeMap<(u32, u32), Vec<TimeHistoryStepPoint>> =
                BTreeMap::new();
            for dr in &raw.joint_displ_rows {
                if !is_th_step_type(dr.step_type.as_deref()) {
                    continue;
                }
                let nid =
                    resolve_or_assign_id(&mut local_map.joints, &dr.joint_name, &mut next_joint_id);
                let th_id = *th_case_ids.entry(dr.load_case.clone()).or_insert_with(|| {
                    resolve_or_assign_id(&mut local_map.load_cases, &dr.load_case, &mut next_th_id)
                });
                let t_key = (dr.step_num * 1_000_000.0).round() as i64;
                let acc = acc_by_key.get(&(dr.load_case.clone(), nid, t_key)).copied();
                series_by_case_node
                    .entry((th_id, nid))
                    .or_default()
                    .push(TimeHistoryStepPoint {
                        time: TimeS::new(dr.step_num),
                        displacement_x: LengthMeter::new(dr.u1 * f.length_to_m),
                        displacement_y: LengthMeter::new(dr.u2 * f.length_to_m),
                        displacement_z: LengthMeter::new(dr.u3 * f.length_to_m),
                        acceleration_x: acc.map(|a| AccelerationMps2::new(a.0)),
                        acceleration_y: acc.map(|a| AccelerationMps2::new(a.1)),
                        acceleration_z: acc.map(|a| AccelerationMps2::new(a.2)),
                    });
            }

            // If only JointAccAbs rows were returned without matching JointDispl, populate from JointAccAbs
            if series_by_case_node.is_empty() {
                for ar in &raw.joint_acc_abs_rows {
                    if !is_th_step_type(ar.step_type.as_deref()) {
                        continue;
                    }
                    let nid = resolve_or_assign_id(
                        &mut local_map.joints,
                        &ar.joint_name,
                        &mut next_joint_id,
                    );
                    let th_id = *th_case_ids.entry(ar.load_case.clone()).or_insert_with(|| {
                        resolve_or_assign_id(
                            &mut local_map.load_cases,
                            &ar.load_case,
                            &mut next_th_id,
                        )
                    });
                    series_by_case_node.entry((th_id, nid)).or_default().push(
                        TimeHistoryStepPoint {
                            time: TimeS::new(ar.step_num),
                            displacement_x: LengthMeter::new(0.0),
                            displacement_y: LengthMeter::new(0.0),
                            displacement_z: LengthMeter::new(0.0),
                            acceleration_x: Some(AccelerationMps2::new(ar.u1 * f.length_to_m)),
                            acceleration_y: Some(AccelerationMps2::new(ar.u2 * f.length_to_m)),
                            acceleration_z: Some(AccelerationMps2::new(ar.u3 * f.length_to_m)),
                        },
                    );
                }
            }

            let mut sets_by_case: BTreeMap<
                u32,
                (Vec<TimeHistoryPeakResponse>, Vec<TimeHistoryStepSeries>),
            > = BTreeMap::new();
            for ((th_id, nid), mut pts) in series_by_case_node {
                pts.sort_by(|a, b| a.time.value().total_cmp(&b.time.value()));
                let mut peak_t = [0.0_f64; 3];
                let mut max_abs_u = [0.0_f64; 3];
                let mut max_abs_a = [0.0_f64; 3];
                let mut has_acc = false;
                let mut min_u = [f64::INFINITY; 3];
                let mut max_u = [f64::NEG_INFINITY; 3];
                for pt in &pts {
                    let t = pt.time.value();
                    let u = [
                        pt.displacement_x.value(),
                        pt.displacement_y.value(),
                        pt.displacement_z.value(),
                    ];
                    for ax in 0..3 {
                        if u[ax].abs() >= max_abs_u[ax] {
                            max_abs_u[ax] = u[ax].abs();
                            peak_t[ax] = t;
                        }
                        min_u[ax] = min_u[ax].min(u[ax]);
                        max_u[ax] = max_u[ax].max(u[ax]);
                    }
                    if let (Some(ax), Some(ay), Some(az)) =
                        (pt.acceleration_x, pt.acceleration_y, pt.acceleration_z)
                    {
                        has_acc = true;
                        max_abs_a[0] = max_abs_a[0].max(ax.value().abs());
                        max_abs_a[1] = max_abs_a[1].max(ay.value().abs());
                        max_abs_a[2] = max_abs_a[2].max(az.value().abs());
                    }
                }
                let entry = sets_by_case.entry(th_id).or_default();
                entry.0.push(TimeHistoryPeakResponse {
                    time_history_case_id: th_id,
                    node_id: nid,
                    peak_time_u_x: TimeS::new(peak_t[0]),
                    peak_time_u_y: TimeS::new(peak_t[1]),
                    peak_time_u_z: TimeS::new(peak_t[2]),
                    max_abs_displacement_x: LengthMeter::new(max_abs_u[0]),
                    max_abs_displacement_y: LengthMeter::new(max_abs_u[1]),
                    max_abs_displacement_z: LengthMeter::new(max_abs_u[2]),
                    max_abs_velocity_x: None,
                    max_abs_velocity_y: None,
                    max_abs_velocity_z: None,
                    max_abs_acceleration_x: has_acc.then(|| AccelerationMps2::new(max_abs_a[0])),
                    max_abs_acceleration_y: has_acc.then(|| AccelerationMps2::new(max_abs_a[1])),
                    max_abs_acceleration_z: has_acc.then(|| AccelerationMps2::new(max_abs_a[2])),
                    min_displacement_x: Some(LengthMeter::new(min_u[0])),
                    max_displacement_x: Some(LengthMeter::new(max_u[0])),
                    min_displacement_y: Some(LengthMeter::new(min_u[1])),
                    max_displacement_y: Some(LengthMeter::new(max_u[1])),
                    min_displacement_z: Some(LengthMeter::new(min_u[2])),
                    max_displacement_z: Some(LengthMeter::new(max_u[2])),
                });
                entry.1.push(TimeHistoryStepSeries {
                    time_history_case_id: th_id,
                    node_id: nid,
                    points: pts,
                });
            }

            for (th_id, (nodal_peaks, step_series)) in sets_by_case {
                time_history_results.push(StructuralTimeHistoryResultSet {
                    time_history_case_id: th_id,
                    nodal_peaks,
                    step_series,
                });
            }
        }

        let dyn_set = StructuralDynamicResultSet {
            schema_version: STRUCTURAL_DYNAMIC_RESULTS_SCHEMA_VERSION.to_string(),
            source,
            modal_results,
            time_history_results,
            warnings: Vec::new(),
        };
        let dyn_bundle = StructuralDynamicResultBundle::build_si(
            dyn_set,
            project_id,
            project_revision,
            model_sha256,
        )
        .map_err(|e| format!("Failed to build SI StructuralDynamicResultBundle: {e}"))?;
        dyn_bundle
            .result_set
            .validate()
            .map_err(|e| format!("SAP2000 StructuralDynamicResultBundle validation failed: {e}"))?;
        let dyn_sha = dyn_bundle.canonical_sha256.clone();
        (Some(dyn_bundle), Some(dyn_sha))
    } else {
        (None, None)
    };

    Ok(Sap2000MappedResults {
        result_bundle,
        result_bundle_sha256,
        dynamic_result_bundle,
        dynamic_result_bundle_sha256,
        reaction_convention: SupportReactionConvention::ReactionOnStructure,
        base_reactions_si,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000BuildThFunc {
    pub name: String,
    pub times_s: Vec<f64>,
    pub values_mps2: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000BuildModalCase {
    pub name: String,
    pub max_modes: i32,
    pub mass_source_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000BuildThCase {
    pub name: String,
    pub is_direct_history: bool,
    pub modal_case_name: Option<String>,
    pub th_func_name: String,
    pub direction_dof: String,
    pub scale_factor: f64,
    pub num_steps: i32,
    pub step_size_s: f64,
    pub damping_ratio: f64,
    pub rayleigh_alpha: Option<f64>,
    pub rayleigh_beta: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000BuildNodalForce {
    pub joint_name: String,
    pub load_pattern: String,
    pub fx_n: f64,
    pub fy_n: f64,
    pub fz_n: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000BuildGroupAssign {
    pub group_name: String,
    pub joint_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000BuildRsFunc {
    pub name: String,
    pub periods_s: Vec<f64>,
    pub values_g: Vec<f64>,
    pub func_damp: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000BuildRsCase {
    pub name: String,
    pub modal_case_name: Option<String>,
    pub rs_func_name: String,
    pub direction_dof: String,
    pub scale_factor: f64,
    pub modal_comb_type: i32,
    pub damping_ratio: f64,
    pub dir_comb_type: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000ModelBuildSpec {
    pub merge_tol_m: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppress_automatic_element_mass: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rigid_body_joint_groups: Vec<Vec<String>>,
    pub materials: Vec<Sap2000RawMaterial>,
    pub frame_sections: Vec<Sap2000RawFrameSection>,
    pub area_sections: Vec<Sap2000RawAreaSection>,
    pub joints: Vec<Sap2000RawJoint>,
    pub frames: Vec<Sap2000RawFrame>,
    pub areas: Vec<Sap2000RawArea>,
    pub load_patterns: Vec<Sap2000RawLoadPattern>,
    pub nodal_forces: Vec<Sap2000BuildNodalForce>,
    pub mass_sources: Vec<Sap2000RawMassSource>,
    pub load_combos: Vec<Sap2000RawLoadCombo>,
    pub modal_cases: Vec<Sap2000BuildModalCase>,
    pub th_functions: Vec<Sap2000BuildThFunc>,
    pub th_cases: Vec<Sap2000BuildThCase>,
    pub groups: Vec<Sap2000BuildGroupAssign>,
    #[serde(default)]
    pub rs_functions: Vec<Sap2000BuildRsFunc>,
    #[serde(default)]
    pub rs_cases: Vec<Sap2000BuildRsCase>,
}

fn trans_is_fixed(b: TranslationalDofBehavior) -> bool {
    matches!(b, TranslationalDofBehavior::Fixed)
}

fn trans_spring(b: TranslationalDofBehavior) -> f64 {
    match b {
        TranslationalDofBehavior::Spring(k) => k.value(),
        _ => 0.0,
    }
}

fn rot_is_fixed(b: RotationalDofBehavior) -> bool {
    matches!(b, RotationalDofBehavior::Fixed)
}

fn rot_spring(b: RotationalDofBehavior) -> f64 {
    match b {
        RotationalDofBehavior::Spring(k) => k.value(),
        _ => 0.0,
    }
}

/// Converts a validated SI [`ExtendedStructuralModel`] into a deterministic
/// [`Sap2000ModelBuildSpec`] for CSI SAP2000 OAPI model creation (`N_m_C`).
pub fn build_sap2000_model_build_spec(
    ext: &ExtendedStructuralModel,
    extra_groups: Vec<Sap2000BuildGroupAssign>,
) -> Result<Sap2000ModelBuildSpec, String> {
    ext.validate()
        .map_err(|e| format!("ExtendedStructuralModel validation failed: {e}"))?;

    let mut materials = Vec::new();
    let mut mat_names: BTreeMap<u32, String> = BTreeMap::new();
    for m in &ext.base.materials {
        let mtype = match m.category {
            MaterialCategory::Steel => "Steel",
            MaterialCategory::Concrete => "Concrete",
            MaterialCategory::Aluminum => "Aluminum",
            MaterialCategory::Masonry => "Masonry",
            MaterialCategory::Timber | MaterialCategory::Other => "Other",
        };
        mat_names.insert(m.id, m.name.clone());
        materials.push(Sap2000RawMaterial {
            name: m.name.clone(),
            mat_type: mtype.to_string(),
            sym_type: 0,
            unit_weight: m.unit_weight.value(),
            mass_density: m
                .density
                .map(|d| d.value())
                .unwrap_or(m.unit_weight.value() / 9.80665),
            e: Some(m.elastic_modulus.value()),
            nu: Some(m.poisson_ratio.value()),
            alpha: m.thermal_expansion_coefficient.map(|a| a.value()),
            g: m.shear_modulus.map(|g| g.value()),
            e_ortho: None,
            nu_ortho: None,
            alpha_ortho: None,
            g_ortho: None,
        });
    }
    let mut ortho_names: BTreeMap<u32, String> = BTreeMap::new();
    for om in &ext.orthotropic_materials {
        let mname = if mat_names.values().any(|n| n == &om.name) {
            format!("{}_ORTHO_{}", om.name, om.id)
        } else {
            om.name.clone()
        };
        let e3 = om.e3.ok_or_else(|| {
            format!(
                "Orthotropic material '{}' (id={}) is missing out-of-plane modulus e3; silent substitution e3=e2 is prohibited",
                om.name, om.id
            )
        })?;
        let g13 = om.g13.ok_or_else(|| {
            format!(
                "Orthotropic material '{}' (id={}) is missing transverse shear modulus g13; silent substitution g13=g12 is prohibited",
                om.name, om.id
            )
        })?;
        let g23 = om.g23.ok_or_else(|| {
            format!(
                "Orthotropic material '{}' (id={}) is missing transverse shear modulus g23; silent substitution g23=g12 is prohibited",
                om.name, om.id
            )
        })?;
        let nu13 = om.nu13.ok_or_else(|| {
            format!(
                "Orthotropic material '{}' (id={}) is missing Poisson ratio nu13; silent substitution nu13=nu12 is prohibited",
                om.name, om.id
            )
        })?;
        let nu23 = om.nu23.ok_or_else(|| {
            format!(
                "Orthotropic material '{}' (id={}) is missing Poisson ratio nu23; silent substitution nu23=nu12 is prohibited",
                om.name, om.id
            )
        })?;
        let [e1, e2, e3] = [om.e1.value(), om.e2.value(), e3.value()];
        // CSI Analysis Reference Manual, Orthotropic Materials, Eq. 3.
        let csi_poisson = [
            om.nu12.value() * (e2 / e1),
            nu13.value() * (e3 / e1),
            nu23.value() * (e3 / e2),
        ];
        ortho_names.insert(om.id, mname.clone());
        materials.push(Sap2000RawMaterial {
            name: mname,
            mat_type: "Other".to_string(),
            sym_type: 1,
            unit_weight: om.unit_weight.value(),
            mass_density: om
                .density
                .map(|d| d.value())
                .unwrap_or(om.unit_weight.value() / 9.80665),
            e: None,
            nu: None,
            alpha: None,
            g: None,
            e_ortho: Some([e1, e2, e3]),
            nu_ortho: Some(csi_poisson),
            alpha_ortho: None,
            g_ortho: Some([om.g12.value(), g13.value(), g23.value()]),
        });
    }

    let mut sec_names: BTreeMap<u32, String> = BTreeMap::new();
    let mut frame_sections = Vec::new();
    for s in &ext.base.cross_sections {
        sec_names.insert(s.id, s.name.clone());
        frame_sections.push(Sap2000RawFrameSection {
            name: s.name.clone(),
            prop_type: s.shape_type.clone(),
            material_name: mat_names.get(&s.material_id).cloned(),
            area: s.area.value(),
            as2: s.shear_area_y.map(|a| a.value()).unwrap_or(0.0),
            as3: s.shear_area_z.map(|a| a.value()).unwrap_or(0.0),
            torsion: s.torsion_constant.value(),
            i22: s.moment_of_inertia_z.value(),
            i33: s.moment_of_inertia_y.value(),
        });
    }

    let mut thick_names: BTreeMap<u32, String> = BTreeMap::new();
    let mut area_sections = Vec::new();
    for st in &ext.surface_thicknesses {
        let mat_name = match st.material {
            MaterialReference::Isotropic(material_id) => mat_names
                .get(&material_id)
                .cloned()
                .ok_or_else(|| format!("Missing isotropic material {material_id}"))?,
            MaterialReference::Orthotropic(material_id) => {
                ortho_names
                    .get(&material_id)
                    .cloned()
                    .ok_or_else(|| format!("Missing orthotropic material {material_id}"))?
            }
        };
        thick_names.insert(st.id, st.name.clone());
        area_sections.push(Sap2000RawAreaSection {
            name: st.name.clone(),
            prop_type_code: 1,
            shell_type_code: 1, // ShellThin default; surface stiffness overrides if needed
            include_drilling_dof: true,
            material_name: mat_name,
            mat_angle_deg: st.orthotropic_rotation_rad.value().to_degrees(),
            thickness: st.thickness.value(),
            bending_thickness: st.thickness.value(),
        });
    }

    let support_by_id: BTreeMap<u32, &StructuralNodalSupport> =
        ext.base.nodal_supports.iter().map(|s| (s.id, s)).collect();
    let mut support_by_node_id: BTreeMap<u32, &StructuralNodalSupport> = BTreeMap::new();
    for s in &ext.base.nodal_supports {
        for &nid in &s.node_ids {
            support_by_node_id.insert(nid, s);
        }
    }
    let mut mass_by_node: BTreeMap<u32, [f64; 6]> = BTreeMap::new();
    for nm in &ext.nodal_masses {
        let e = mass_by_node.entry(nm.node_id).or_insert([0.0; 6]);
        e[0] += nm.mass_x.value();
        e[1] += nm.mass_y.value();
        e[2] += nm.mass_z.value();
        e[3] += nm.inertia_xx_kg_m2.map(|v| v.value()).unwrap_or(0.0);
        e[4] += nm.inertia_yy_kg_m2.map(|v| v.value()).unwrap_or(0.0);
        e[5] += nm.inertia_zz_kg_m2.map(|v| v.value()).unwrap_or(0.0);
    }

    let mut joints = Vec::with_capacity(ext.base.nodes.len());
    for n in &ext.base.nodes {
        let resolved_support = n
            .support_id
            .and_then(|id| support_by_id.get(&id).copied())
            .or_else(|| support_by_node_id.get(&n.id).copied());
        let (restraint, spring) = if let Some(sid) = resolved_support {
            (
                [
                    trans_is_fixed(sid.translation_x),
                    trans_is_fixed(sid.translation_y),
                    trans_is_fixed(sid.translation_z),
                    rot_is_fixed(sid.rotation_x),
                    rot_is_fixed(sid.rotation_y),
                    rot_is_fixed(sid.rotation_z),
                ],
                [
                    trans_spring(sid.translation_x),
                    trans_spring(sid.translation_y),
                    trans_spring(sid.translation_z),
                    rot_spring(sid.rotation_x),
                    rot_spring(sid.rotation_y),
                    rot_spring(sid.rotation_z),
                ],
            )
        } else {
            ([false; 6], [0.0; 6])
        };
        joints.push(Sap2000RawJoint {
            name: n.id.to_string(),
            x: n.x.value(),
            y: n.y.value(),
            z: n.z.value(),
            restraint,
            spring,
            mass: mass_by_node.get(&n.id).copied().unwrap_or([0.0; 6]),
            local_axes_deg: [0.0; 3],
            local_axes_advanced: false,
        });
    }

    let line_by_id: BTreeMap<u32, &StructuralLine> =
        ext.base.lines.iter().map(|l| (l.id, l)).collect();
    let hinge_by_id: BTreeMap<u32, &StructuralMemberHinge> =
        ext.base.member_hinges.iter().map(|h| (h.id, h)).collect();
    let mut frames = Vec::with_capacity(ext.base.members.len());
    for m in &ext.base.members {
        let line = line_by_id
            .get(&m.line_id)
            .ok_or_else(|| format!("Missing line {} for member {}", m.line_id, m.id))?;
        let p1 = line.node_ids.first().ok_or("Empty line")?.to_string();
        let p2 = line.node_ids.last().ok_or("Empty line")?.to_string();
        let sec = sec_names
            .get(&m.section_id)
            .cloned()
            .ok_or_else(|| format!("Missing section {} for member {}", m.section_id, m.id))?;
        let (rel_i, stiff_i) = if let Some(h) = m.start_hinge_id.and_then(|id| hinge_by_id.get(&id))
        {
            (
                [
                    !trans_is_fixed(h.axial_x),
                    !trans_is_fixed(h.shear_y),
                    !trans_is_fixed(h.shear_z),
                    !rot_is_fixed(h.torsion_x),
                    !rot_is_fixed(h.bending_y),
                    !rot_is_fixed(h.bending_z),
                ],
                [
                    trans_spring(h.axial_x),
                    trans_spring(h.shear_y),
                    trans_spring(h.shear_z),
                    rot_spring(h.torsion_x),
                    rot_spring(h.bending_y),
                    rot_spring(h.bending_z),
                ],
            )
        } else {
            ([false; 6], [0.0; 6])
        };
        let (rel_j, stiff_j) = if let Some(h) = m.end_hinge_id.and_then(|id| hinge_by_id.get(&id)) {
            (
                [
                    !trans_is_fixed(h.axial_x),
                    !trans_is_fixed(h.shear_y),
                    !trans_is_fixed(h.shear_z),
                    !rot_is_fixed(h.torsion_x),
                    !rot_is_fixed(h.bending_y),
                    !rot_is_fixed(h.bending_z),
                ],
                [
                    trans_spring(h.axial_x),
                    trans_spring(h.shear_y),
                    trans_spring(h.shear_z),
                    rot_spring(h.torsion_x),
                    rot_spring(h.bending_y),
                    rot_spring(h.bending_z),
                ],
            )
        } else {
            ([false; 6], [0.0; 6])
        };
        frames.push(Sap2000RawFrame {
            name: m.id.to_string(),
            point1: p1,
            point2: p2,
            section_name: sec,
            auto_select_list: None,
            frame_type: Some(format!("{:?}", m.member_type)),
            release_i: rel_i,
            release_j: rel_j,
            release_start_stiffness: stiff_i,
            release_end_stiffness: stiff_j,
            local_axis_angle_deg: m.rotation_angle_rad.value().to_degrees(),
            local_axes_advanced: false,
        });
    }

    let node_map: BTreeMap<u32, &StructuralNode> =
        ext.base.nodes.iter().map(|n| (n.id, n)).collect();
    let mut areas = Vec::with_capacity(ext.surfaces.len());
    for sf in &ext.surfaces {
        let tname = thick_names.get(&sf.thickness_id).cloned().ok_or_else(|| {
            format!(
                "Missing surface_thickness {} for surface {}",
                sf.thickness_id, sf.id
            )
        })?;
        let base_rot_rad = sf.local_axes.local_rotation_rad.value();
        let ang = if let Some(explicit_x) = sf.local_axes.explicit_x_axis {
            let (normal, _, _, _) =
                StructuralSurface::polygon_metrics(&sf.boundary_node_ids, &node_map).map_err(
                    |e| {
                        format!(
                            "Surface {} ('{}') polygon metrics failed: {e}",
                            sf.id, sf.name
                        )
                    },
                )?;
            crate::engineering_readiness::sap2000_area_rotation_from_explicit_x(
                normal,
                explicit_x,
                base_rot_rad,
            )
            .map_err(|e| {
                format!(
                    "Surface {} ('{}') explicit_x_axis invalid: {e}",
                    sf.id, sf.name
                )
            })?
            .to_degrees()
        } else {
            base_rot_rad.to_degrees()
        };
        areas.push(Sap2000RawArea {
            name: sf.id.to_string(),
            point_names: sf
                .boundary_node_ids
                .iter()
                .map(ToString::to_string)
                .collect(),
            property_name: tname,
            local_axis_angle_deg: ang,
            local_axes_advanced: false,
        });
    }

    let mut lc_names: BTreeMap<u32, String> = BTreeMap::new();
    let mut load_patterns = Vec::new();
    for lc in &ext.base.load_cases {
        lc_names.insert(lc.id, lc.name.clone());
        let ptype = match lc.action_category {
            LoadActionCategory::Permanent => "Dead",
            LoadActionCategory::Variable => "Live",
            LoadActionCategory::Wind => "Wind",
            LoadActionCategory::Seismic => "Quake",
            LoadActionCategory::Snow
            | LoadActionCategory::Temperature
            | LoadActionCategory::Accidental
            | LoadActionCategory::Other => "Other",
        };
        load_patterns.push(Sap2000RawLoadPattern {
            name: lc.name.clone(),
            pattern_type: ptype.to_string(),
            self_weight_multiplier: if lc.self_weight_active {
                lc.self_weight_factor[2].value().abs()
            } else {
                0.0
            },
        });
    }

    let mut nodal_forces = Vec::new();
    for nf in &ext.base.nodal_forces {
        let lp_name = lc_names.get(&nf.load_case_id).cloned().ok_or_else(|| {
            format!(
                "Missing load_case {} for nodal_force {}",
                nf.load_case_id, nf.id
            )
        })?;
        nodal_forces.push(Sap2000BuildNodalForce {
            joint_name: nf.node_id.to_string(),
            load_pattern: lp_name,
            fx_n: nf.fx.value(),
            fy_n: nf.fy.value(),
            fz_n: nf.fz.value(),
        });
    }

    let mut mass_sources = Vec::new();
    if !ext.load_to_mass_conversions.is_empty() || !ext.nodal_masses.is_empty() {
        let mut loads = Vec::new();
        for ltm in &ext.load_to_mass_conversions {
            let already_in_nodal_inventory = ext.nodal_mass_includes_elements
                && ext
                    .base
                    .load_cases
                    .iter()
                    .any(|case| case.id == ltm.load_case_id && case.self_weight_active);
            if ltm.factor.value() > 0.0 && !already_in_nodal_inventory {
                if let Some(lp) = lc_names.get(&ltm.load_case_id) {
                    loads.push(Sap2000RawMassSourceLoad {
                        load_pattern: lp.clone(),
                        scale_factor: ltm.factor.value(),
                    });
                }
            }
        }
        // CSI SAP2000 v26 couples MassFromElements and MassFromMasses into a single switch
        // (setting MassFromElements=false clears MassFromMasses too). Emit both=true when enabled.
        mass_sources.push(Sap2000RawMassSource {
            name: "MSSSRC1".to_string(),
            mass_from_elements: true,
            mass_from_masses: true,
            mass_from_loads: !loads.is_empty(),
            is_default: true,
            loads,
        });
    }

    let mut modal_names: BTreeMap<u32, String> = BTreeMap::new();
    let mut modal_cases = Vec::new();
    for mc in &ext.modal_analysis_settings {
        modal_names.insert(mc.id, mc.name.clone());
        modal_cases.push(Sap2000BuildModalCase {
            name: mc.name.clone(),
            max_modes: mc.mode_count.max(1) as i32,
            mass_source_name: mass_sources.first().map(|m| m.name.clone()),
        });
    }

    let mut acc_names: BTreeMap<u32, String> = BTreeMap::new();
    let mut th_functions = Vec::new();
    for acc in &ext.accelerograms {
        if acc.samples.len() < 2 {
            return Err(format!(
                "Accelerogram '{}' (id={}) must have at least 2 samples (got {})",
                acc.name,
                acc.id,
                acc.samples.len()
            ));
        }
        let mut prev_t: Option<f64> = None;
        let mut times_s = Vec::with_capacity(acc.samples.len());
        let mut values_mps2 = Vec::with_capacity(acc.samples.len());
        for (sidx, s) in acc.samples.iter().enumerate() {
            let t = s.time.value();
            let a = s.acceleration.value();
            if !t.is_finite() || !a.is_finite() {
                return Err(format!(
                    "Accelerogram '{}' sample {} contains non-finite time or acceleration",
                    acc.name, sidx
                ));
            }
            if let Some(pt) = prev_t {
                if t <= pt {
                    return Err(format!(
                        "Accelerogram '{}' timestamps must strictly increase (sample {} has t={} <= {})",
                        acc.name, sidx, t, pt
                    ));
                }
            }
            prev_t = Some(t);
            times_s.push(t);
            values_mps2.push(a);
        }
        acc_names.insert(acc.id, acc.name.clone());
        th_functions.push(Sap2000BuildThFunc {
            name: acc.name.clone(),
            times_s,
            values_mps2,
        });
    }

    let damp_by_id: BTreeMap<u32, &DampingModel> = ext
        .damping_definitions
        .iter()
        .map(|d| (d.id, &d.model))
        .collect();
    let th_set_by_id: BTreeMap<u32, &crate::StructuralTimeHistoryAnalysisSettings> = ext
        .time_history_analysis_settings
        .iter()
        .map(|s| (s.id, s))
        .collect();

    let mut th_cases = Vec::new();
    for thc in &ext.time_history_cases {
        let th_set = th_set_by_id
            .get(&thc.analysis_setting_id)
            .ok_or_else(|| format!("Missing time_history_setting {}", thc.analysis_setting_id))?;
        let ex = thc
            .excitations
            .first()
            .ok_or_else(|| format!("Time-history case '{}' has no excitations", thc.name))?;
        let func_name = acc_names
            .get(&ex.accelerogram_id)
            .cloned()
            .ok_or_else(|| format!("Missing accelerogram {}", ex.accelerogram_id))?;
        let dt_val = th_set.time_step.value();
        let dur_val = th_set.duration.value();
        let scale_val = ex.scale_factor.value();
        if !dt_val.is_finite() || dt_val <= 0.0 || !dur_val.is_finite() || dur_val <= 0.0 {
            return Err(format!(
                "Time-history case '{}' has non-positive or non-finite time_step ({dt_val}) or duration ({dur_val})",
                thc.name
            ));
        }
        if !scale_val.is_finite() || scale_val <= 0.0 {
            return Err(format!(
                "Time-history case '{}' has non-positive or non-finite scale_factor ({scale_val})",
                thc.name
            ));
        }
        let is_direct = matches!(
            th_set.integration_scheme,
            crate::TimeIntegrationScheme::NewmarkBeta { .. }
                | crate::TimeIntegrationScheme::HhtAlpha { .. }
                | crate::TimeIntegrationScheme::LinearAcceleration
        );
        let dir_dof = match ex.direction {
            ExcitationAxis::GlobalX => "U1",
            ExcitationAxis::GlobalY => "U2",
            ExcitationAxis::GlobalZ => "U3",
            ExcitationAxis::ArbitraryVector(v) => {
                if (v[0] - 1.0).abs() < 1.0e-9 && v[1].abs() < 1.0e-9 && v[2].abs() < 1.0e-9 {
                    "U1"
                } else if v[0].abs() < 1.0e-9 && (v[1] - 1.0).abs() < 1.0e-9 && v[2].abs() < 1.0e-9
                {
                    "U2"
                } else if v[0].abs() < 1.0e-9 && v[1].abs() < 1.0e-9 && (v[2] - 1.0).abs() < 1.0e-9
                {
                    "U3"
                } else {
                    return Err(format!(
                        "Time-history case '{}' uses non-axis ExcitationAxis::ArbitraryVector({:?}); silent fallback to U1 is prohibited",
                        thc.name, v
                    ));
                }
            }
        };
        let (zeta, r_alpha, r_beta) = match damp_by_id.get(&th_set.damping_id) {
            Some(DampingModel::ConstantModalDamping { damping_ratio }) => {
                (damping_ratio.value(), None, None)
            }
            Some(DampingModel::RayleighDamping {
                alpha_mass_coeff,
                beta_stiffness_coeff,
                ..
            }) => (
                0.02,
                Some(alpha_mass_coeff.value()),
                Some(beta_stiffness_coeff.value()),
            ),
            _ => (0.02, None, None),
        };
        let num_steps = ((dur_val / dt_val).round() as i32).max(1);
        th_cases.push(Sap2000BuildThCase {
            name: thc.name.clone(),
            is_direct_history: is_direct,
            modal_case_name: th_set
                .modal_analysis_setting_id
                .and_then(|id| modal_names.get(&id).cloned()),
            th_func_name: func_name,
            direction_dof: dir_dof.to_string(),
            scale_factor: scale_val,
            num_steps,
            step_size_s: dt_val,
            damping_ratio: zeta,
            rayleigh_alpha: r_alpha,
            rayleigh_beta: r_beta,
        });
    }

    let mut load_combos = Vec::new();
    for cb in &ext.base.load_combinations {
        let mut items = Vec::new();
        for it in &cb.items {
            if let Some(cname) = lc_names.get(&it.load_case_id) {
                items.push(Sap2000RawLoadComboItem {
                    cname_type: "LoadCase".to_string(),
                    cname: cname.clone(),
                    scale_factor: it.factor.value(),
                });
            }
        }
        load_combos.push(Sap2000RawLoadCombo {
            name: cb.name.clone(),
            combo_type_code: 0,
            items,
        });
    }

    Ok(Sap2000ModelBuildSpec {
        merge_tol_m: 1.0e-4,
        suppress_automatic_element_mass: ext.nodal_mass_includes_elements,
        rigid_body_joint_groups: ext
            .rigid_body_node_groups
            .iter()
            .map(|group| group.iter().map(u32::to_string).collect())
            .collect(),
        materials,
        frame_sections,
        area_sections,
        joints,
        frames,
        areas,
        load_patterns,
        nodal_forces,
        mass_sources,
        load_combos,
        modal_cases,
        th_functions,
        th_cases,
        groups: extra_groups,
        rs_functions: Vec::new(),
        rs_cases: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sap2000_metadata_validation_and_unit_factors() {
        assert_eq!(Sap2000UnitPreset::KnMeterC.sap2000_eunits_code(), 6);
        assert_eq!(Sap2000UnitPreset::KnMeterC.to_si_factors(), (1_000.0, 1.0));

        assert_eq!(Sap2000UnitPreset::ALL.len(), 16);
        for (idx, preset) in Sap2000UnitPreset::ALL.iter().enumerate() {
            let expected_code = (idx + 1) as i32;
            assert_eq!(preset.sap2000_eunits_code(), expected_code);
            assert_eq!(
                Sap2000UnitPreset::from_sap2000_eunits_code(expected_code),
                Some(*preset)
            );
            let (f_scale, l_scale) = preset.to_si_factors();
            assert!(f_scale.is_finite() && f_scale > 0.0);
            assert!(l_scale.is_finite() && l_scale > 0.0);

            let serialized = serde_json::to_string(preset).unwrap();
            let roundtrip: Sap2000UnitPreset = serde_json::from_str(&serialized).unwrap();
            assert_eq!(roundtrip, *preset);
        }

        assert_eq!(Sap2000UnitPreset::from_sap2000_eunits_code(0), None);
        assert_eq!(Sap2000UnitPreset::from_sap2000_eunits_code(17), None);
        assert_eq!(Sap2000UnitPreset::from_sap2000_eunits_code(-1), None);

        let valid = Sap2000ModelMetadata {
            schema_version: SAP2000_EXTENSIONS_SCHEMA_VERSION.to_string(),
            model_file_name: "tower_frame.sdb".to_string(),
            sap2000_version_hint: Some("26.0.0".to_string()),
            unit_preset: Sap2000UnitPreset::KnMeterC,
            load_patterns: vec![Sap2000LoadPatternRef {
                name: "DEAD".to_string(),
                pattern_type: "Dead".to_string(),
                self_weight_multiplier_milli: 1000,
            }],
            load_combos: vec![Sap2000LoadComboRef {
                name: "COMB1".to_string(),
                combo_type: "Linear Add".to_string(),
                case_names: vec!["DEAD".to_string()],
            }],
            is_mock_data: true,
        };
        assert!(valid.validate().is_ok());

        let mut traversal = valid;
        traversal.model_file_name = "../escape.sdb".to_string();
        assert!(matches!(
            traversal.validate(),
            Err(Sap2000ExtensionError::InvalidModelFileName(_))
        ));
    }

    #[test]
    fn sap2000_raw_snapshot_maps_frame_shell_orthotropic_and_unsupported_to_validated_si_model() {
        let snapshot = Sap2000RawModelSnapshot {
            database_eunits_code: 3, // kip_in_F
            present_eunits_code: 6,  // kN_m_C
            coord_system: "GLOBAL".to_string(),
            joints: vec![
                Sap2000RawJoint {
                    name: "J1".to_string(),
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    restraint: [true, true, true, false, false, false],
                    spring: [0.0; 6],
                    mass: [0.0; 6],
                    local_axes_deg: [0.0; 3],
                    local_axes_advanced: false,
                },
                Sap2000RawJoint {
                    name: "J2".to_string(),
                    x: 4.0,
                    y: 0.0,
                    z: 0.0,
                    restraint: [false, true, true, false, false, false],
                    spring: [100.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                    mass: [0.0; 6],
                    local_axes_deg: [0.0; 3],
                    local_axes_advanced: false,
                },
                Sap2000RawJoint {
                    name: "J3".to_string(),
                    x: 4.0,
                    y: 3.0,
                    z: 0.0,
                    restraint: [false; 6],
                    spring: [0.0; 6],
                    mass: [0.0; 6],
                    local_axes_deg: [0.0; 3],
                    local_axes_advanced: false,
                },
                Sap2000RawJoint {
                    name: "J4".to_string(),
                    x: 0.0,
                    y: 3.0,
                    z: 0.0,
                    restraint: [false; 6],
                    spring: [0.0; 6],
                    mass: [0.0; 6],
                    local_axes_deg: [0.0; 3],
                    local_axes_advanced: false,
                },
            ],
            frames: vec![Sap2000RawFrame {
                name: "F1".to_string(),
                point1: "J1".to_string(),
                point2: "J2".to_string(),
                section_name: "SEC1".to_string(),
                auto_select_list: None,
                frame_type: Some("Straight".to_string()),
                release_i: [false, false, false, false, true, true],
                release_j: [false; 6],
                release_start_stiffness: [0.0; 6],
                release_end_stiffness: [0.0; 6],
                local_axis_angle_deg: 0.0,
                local_axes_advanced: false,
            }],
            areas: vec![Sap2000RawArea {
                name: "A1".to_string(),
                point_names: vec![
                    "J1".to_string(),
                    "J2".to_string(),
                    "J3".to_string(),
                    "J4".to_string(),
                ],
                property_name: "SHELL1".to_string(),
                local_axis_angle_deg: 15.0,
                local_axes_advanced: false,
            }],
            materials: vec![
                Sap2000RawMaterial {
                    name: "STEEL".to_string(),
                    mat_type: "Steel".to_string(),
                    sym_type: 0,
                    unit_weight: 77.0,
                    mass_density: 7.85,
                    e: Some(2.0e8),
                    nu: Some(0.3),
                    alpha: Some(1.2e-5),
                    g: Some(7.69e7),
                    e_ortho: None,
                    nu_ortho: None,
                    alpha_ortho: None,
                    g_ortho: None,
                },
                Sap2000RawMaterial {
                    name: "BALSA".to_string(),
                    mat_type: "NoDesign".to_string(),
                    sym_type: 1,
                    unit_weight: 1.5,
                    mass_density: 0.15,
                    e: None,
                    nu: None,
                    alpha: None,
                    g: None,
                    e_ortho: Some([3.0e6, 1.5e5, 1.5e5]),
                    nu_ortho: Some([0.015, 0.015, 0.2]),
                    alpha_ortho: Some([0.0; 3]),
                    g_ortho: Some([2.0e5, 1.5e5, 1.5e5]),
                },
            ],
            frame_sections: vec![Sap2000RawFrameSection {
                name: "SEC1".to_string(),
                prop_type: "Rectangular".to_string(),
                material_name: Some("STEEL".to_string()),
                area: 0.02,
                as2: 0.016,
                as3: 0.016,
                torsion: 1.0e-5,
                i22: 2.0e-5,
                i33: 8.0e-5,
            }],
            area_sections: vec![Sap2000RawAreaSection {
                name: "SHELL1".to_string(),
                prop_type_code: 1,
                shell_type_code: 1,
                include_drilling_dof: true,
                material_name: "BALSA".to_string(),
                mat_angle_deg: 0.0,
                thickness: 0.005,
                bending_thickness: 0.005,
            }],
            load_patterns: vec![Sap2000RawLoadPattern {
                name: "DEAD".to_string(),
                pattern_type: "Dead".to_string(),
                self_weight_multiplier: 1.0,
            }],
            load_cases: vec![
                Sap2000RawLoadCase {
                    name: "DEAD".to_string(),
                    case_type: "LinearStatic".to_string(),
                    sub_type: 1,
                },
                Sap2000RawLoadCase {
                    name: "MODAL".to_string(),
                    case_type: "Modal".to_string(),
                    sub_type: 1,
                },
            ],
            load_combos: vec![Sap2000RawLoadCombo {
                name: "U1".to_string(),
                combo_type_code: 0,
                items: vec![Sap2000RawLoadComboItem {
                    cname_type: "LoadCase".to_string(),
                    cname: "DEAD".to_string(),
                    scale_factor: 1.4,
                }],
            }],
            mass_sources: vec![],
            database_tables_cross_check: None,
            unsupported_notices: vec![],
        };

        let mapped = map_sap2000_snapshot_to_extended_model(
            "D:\\scratch\\tower.sdb",
            Some("26.2.0"),
            false,
            &snapshot,
        )
        .expect("mapping succeeds");

        mapped
            .extended_model
            .validate()
            .expect("SI model validates");
        assert_eq!(mapped.extended_model.base.nodes.len(), 4);
        assert_eq!(mapped.extended_model.base.members.len(), 1);
        assert_eq!(mapped.extended_model.base.member_hinges.len(), 1);
        assert_eq!(mapped.extended_model.orthotropic_materials.len(), 1);
        let ortho = &mapped.extended_model.orthotropic_materials[0];
        assert!((ortho.nu12.value() - 0.3).abs() < 1e-12);
        assert!((ortho.nu13.unwrap().value() - 0.3).abs() < 1e-12);
        assert!((ortho.nu23.unwrap().value() - 0.2).abs() < 1e-12);
        let build = build_sap2000_model_build_spec(&mapped.extended_model, vec![]).unwrap();
        let poisson = build
            .materials
            .iter()
            .find(|m| m.name == "BALSA")
            .unwrap()
            .nu_ortho
            .unwrap();
        for (actual, expected) in poisson.into_iter().zip([0.015, 0.015, 0.2]) {
            assert!((actual - expected).abs() < 1e-12);
        }
        assert_eq!(mapped.extended_model.surfaces.len(), 1);
        assert_eq!(
            mapped.extended_model.base.cross_sections[0]
                .moment_of_inertia_y
                .value(),
            8.0e-5
        );
        assert_eq!(
            mapped.extended_model.base.cross_sections[0]
                .moment_of_inertia_z
                .value(),
            2.0e-5
        );
        assert_eq!(mapped.name_map.joints.get("J2"), Some(&2));
        assert_eq!(mapped.name_map.areas.get("A1"), Some(&1));
        assert_eq!(mapped.unsupported_entities.len(), 1); // MODAL non-static notice
    }

    #[test]
    fn sap2000_results_map_to_validated_static_and_modal_si_bundles() {
        let mut name_map = Sap2000NameMap::default();
        name_map.joints.insert("J1".to_string(), 1);
        name_map.joints.insert("J2".to_string(), 2);
        name_map.frames.insert("F1".to_string(), 1);
        name_map.load_cases.insert("DEAD".to_string(), 1);

        let raw = Sap2000RawResultsSnapshot {
            model_file: "tower.sdb".to_string(),
            present_eunits_code: 5, // kN, mm, C -> f=1000 N, l=0.001 m, moment=1 N·m
            program_version: Some("26.2.0".to_string()),
            oapi_version: Some(2.006),
            joint_displ_rows: vec![Sap2000RawJointDisplRow {
                joint_name: "J2".to_string(),
                load_case: "DEAD".to_string(),
                step_type: None,
                step_num: 0.0,
                u1: 12.5, // 12.5 mm = 0.0125 m
                u2: 0.0,
                u3: -1.5,
                r1: 0.0,
                r2: 0.002,
                r3: 0.0,
            }],
            joint_react_rows: vec![Sap2000RawJointReactRow {
                joint_name: "J1".to_string(),
                load_case: "DEAD".to_string(),
                step_type: None,
                step_num: 0.0,
                f1: 0.0,
                f2: 0.0,
                f3: 50.0, // 50 kN = 50_000 N
                m1: 0.0,
                m2: 1000.0, // 1000 kN·mm = 1000 N·m
                m3: 0.0,
            }],
            base_react_rows: vec![Sap2000RawBaseReactRow {
                load_case: "DEAD".to_string(),
                step_type: None,
                step_num: 0.0,
                fx: 0.0,
                fy: 0.0,
                fz: 50.0,
                mx: 0.0,
                my: 1000.0,
                mz: 0.0,
            }],
            frame_force_rows: vec![Sap2000RawFrameForceRow {
                frame_name: "F1".to_string(),
                station: 0.0,
                load_case: "DEAD".to_string(),
                step_type: None,
                step_num: 0.0,
                p: -50.0,
                v2: 0.0,
                v3: 0.0,
                t: 0.0,
                m2: 0.0,
                m3: 1000.0,
            }],
            area_force_rows: vec![],
            modal_period_rows: vec![Sap2000RawModalPeriodRow {
                load_case: "MODAL".to_string(),
                mode_num: 1,
                period_s: 0.5,
                frequency_hz: 2.0,
                circ_freq_rad_s: 12.5663706,
                eigen_value: 157.91367,
                ux: 0.85,
                uy: 0.0,
                uz: 0.0,
                sum_ux: 0.85,
                sum_uy: 0.0,
                sum_uz: 0.0,
                rx: 0.0,
                ry: 0.0,
                rz: 0.0,
                sum_rx: 0.0,
                sum_ry: 0.0,
                sum_rz: 0.0,
            }],
            mode_shape_rows: vec![Sap2000RawModeShapeRow {
                load_case: "MODAL".to_string(),
                mode_num: 1,
                joint_name: "J2".to_string(),
                u1: 1000.0, // 1000 mm = 1.0 m
                u2: 0.0,
                u3: 0.0,
                r1: 0.0,
                r2: 0.0,
                r3: 0.0,
            }],
            joint_acc_abs_rows: vec![],
        };

        let mapped = map_sap2000_results_to_bundles(
            &raw,
            Some(&name_map),
            Some("PROJ-1".to_string()),
            Some(1),
            Some("a".repeat(64)),
        )
        .expect("results mapping succeeds");

        mapped
            .result_bundle
            .validate()
            .expect("static bundle valid");
        assert!(
            (mapped.result_bundle.result_set.nodal_displacements[0]
                .u_x
                .value()
                - 0.0125)
                .abs()
                < 1e-12
        );
        assert!(
            (mapped.result_bundle.result_set.support_reactions[0]
                .r_z
                .value()
                - 50_000.0)
                .abs()
                < 1e-9
        );
        assert_eq!(
            mapped.reaction_convention,
            SupportReactionConvention::ReactionOnStructure
        );
        let dyn_bundle = mapped
            .dynamic_result_bundle
            .expect("modal dynamic bundle expected");
        dyn_bundle
            .result_set
            .validate()
            .expect("dynamic bundle valid");
        assert_eq!(dyn_bundle.result_set.modal_results[0].modes.len(), 1);
    }
}
