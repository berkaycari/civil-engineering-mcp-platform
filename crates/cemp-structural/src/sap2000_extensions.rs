//! Typed CSI SAP2000 adapter extension models and unit-preset mappings (`cemp.sap2000.extensions.v1`).
//!
//! Keeps SAP2000-specific metadata strongly typed and explicitly bound to SI conversion
//! semantics without polluting the vendor-neutral [`crate::ExtendedStructuralModel`] core.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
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
}
