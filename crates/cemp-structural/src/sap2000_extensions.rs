//! Typed CSI SAP2000 adapter extension models and unit-preset mappings (`cemp.sap2000.extensions.v1`).
//!
//! Keeps SAP2000-specific metadata strongly typed and explicitly bound to SI conversion
//! semantics without polluting the vendor-neutral [`crate::ExtendedStructuralModel`] core.

use crate::verification::{InputProvenanceStatus, UnsupportedEntityKind, UnsupportedEntityNotice};
use crate::{
    CombinationType, ExtendedStructuralModel, LineType, LoadActionCategory, LoadCombinationItem,
    MaterialCategory, MaterialReference, RotationalDofBehavior, StructuralCrossSection,
    StructuralLine, StructuralLoadCase, StructuralLoadCombination, StructuralMaterial,
    StructuralMember, StructuralMemberHinge, StructuralModel, StructuralModelMetadata,
    StructuralNodalSupport, StructuralNode, StructuralOrthotropicMaterial, StructuralSurface,
    StructuralSurfaceClassification, StructuralSurfaceLocalAxes, StructuralSurfaceThickness,
    SurfaceStiffnessType, TranslationalDofBehavior,
};
use cemp_units::{
    AngleRad, AreaM2, DensityKgM3, FiniteFactor, LengthMeter, PoissonRatio,
    RotationalStiffnessNmRad, SecondMomentOfAreaM4, SpecificWeightNM3, StressPa,
    ThermalExpansionPerK, TranslationalStiffnessNM,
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
                nu12: FiniteFactor::try_new(nuo[0]).map_err(|e| e.to_string())?,
                nu13: Some(FiniteFactor::try_new(nuo[1]).map_err(|e| e.to_string())?),
                nu23: Some(FiniteFactor::try_new(nuo[2]).map_err(|e| e.to_string())?),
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

    // 4. Joints -> StructuralNode + StructuralNodalSupport
    let mut nodes = Vec::with_capacity(snapshot.joints.len());
    let mut supports = Vec::new();
    let mut support_id: u32 = 1;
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

        if j.mass.iter().any(|&m| m > 0.0) {
            unsupported.push(UnsupportedEntityNotice {
                kind: UnsupportedEntityKind::DynamicAnalysis,
                entity_id: Some(j.name.clone()),
                name: Some(j.name.clone()),
                reason: format!(
                    "Joint '{}' carries explicit nodal mass; full dynamic mass mapping deferred to SAP-6.",
                    j.name
                ),
                blocking_for_level7: false,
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
        members.push(StructuralMember {
            id: mid,
            line_id: lid,
            member_type: crate::MemberType::Other,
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
                    nu_ortho: Some([0.3, 0.3, 0.2]),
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
}
