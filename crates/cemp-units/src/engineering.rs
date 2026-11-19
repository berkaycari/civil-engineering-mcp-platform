use crate::{Dimension, UnitError, CELSIUS_TO_KELVIN_OFFSET, STANDARD_GRAVITY_M_S2};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum EngineeringUnit {
    M,
    Mm,
    Cm,
    M2,
    Mm2,
    M3,
    Mm3,
    M4,
    Cm4,
    Mm4,
    G,
    Kg,
    Tonne,
    N,
    KN,
    NPerM,
    KNPerM,
    StiffnessNPerM,
    StiffnessKNPerM,
    Nm,
    KNm,
    NmPerM,
    KNmPerM,
    Pa,
    KPa,
    MPa,
    NPerM2,
    KNPerM2,
    NM3,
    KNM3,
    KgM3,
    KgM2,
    Rad,
    Mrad,
    Deg,
    Mps2,
    StandardGravityG,
    Gal,
    NmPerRad,
    KNmPerRad,
    K,
    DegC,
    DeltaK,
    DeltaDegC,
    PerK,
    PerDegC,
    PerS,
    RayleighS,
    S,
    Ms,
    Hz,
    RadPerS,
    Mps,
    Mmps,
    Dimensionless,
    Percent,
}

impl EngineeringUnit {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::M => "m",
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::M2 => "m²",
            Self::Mm2 => "mm²",
            Self::M3 => "m³",
            Self::Mm3 => "mm³",
            Self::M4 => "m⁴",
            Self::Cm4 => "cm⁴",
            Self::Mm4 => "mm⁴",
            Self::G => "g",
            Self::Kg => "kg",
            Self::Tonne => "t",
            Self::N => "N",
            Self::KN => "kN",
            Self::NPerM => "N/m",
            Self::KNPerM => "kN/m",
            Self::StiffnessNPerM => "N/m (stiffness)",
            Self::StiffnessKNPerM => "kN/m (stiffness)",
            Self::Nm => "N·m",
            Self::KNm => "kN·m",
            Self::NmPerM => "N·m/m",
            Self::KNmPerM => "kN·m/m",
            Self::Pa => "Pa",
            Self::KPa => "kPa",
            Self::MPa => "MPa",
            Self::NPerM2 => "N/m²",
            Self::KNPerM2 => "kN/m²",
            Self::NM3 => "N/m³",
            Self::KNM3 => "kN/m³",
            Self::KgM3 => "kg/m³",
            Self::KgM2 => "kg·m²",
            Self::Rad => "rad",
            Self::Mrad => "mrad",
            Self::Deg => "deg",
            Self::Mps2 => "m/s²",
            Self::StandardGravityG => "g₀",
            Self::Gal => "cm/s²",
            Self::NmPerRad => "N·m/rad",
            Self::KNmPerRad => "kN·m/rad",
            Self::K => "K",
            Self::DegC => "°C",
            Self::DeltaK => "ΔK",
            Self::DeltaDegC => "Δ°C",
            Self::PerK => "1/K",
            Self::PerDegC => "1/°C",
            Self::PerS => "1/s",
            Self::RayleighS => "s (rayleigh)",
            Self::S => "s",
            Self::Ms => "ms",
            Self::Hz => "Hz",
            Self::RadPerS => "rad/s",
            Self::Mps => "m/s",
            Self::Mmps => "mm/s",
            Self::Dimensionless => "dimensionless",
            Self::Percent => "%",
        }
    }

    pub fn parse(symbol: &str) -> Option<Self> {
        let trimmed = symbol.trim();
        match trimmed {
            "degC" => return Some(Self::DegC),
            "m4" | "m^4" => return Some(Self::M4),
            "cm4" | "cm^4" => return Some(Self::Cm4),
            "mm4" | "mm^4" => return Some(Self::Mm4),
            "N/m^2" => return Some(Self::NPerM2),
            "kN/m^2" => return Some(Self::KNPerM2),
            "m2" | "m^2" => return Some(Self::M2),
            "mm2" | "mm^2" => return Some(Self::Mm2),
            "m3" | "m^3" => return Some(Self::M3),
            "mm3" | "mm^3" => return Some(Self::Mm3),
            "N.m" | "N*m" => return Some(Self::Nm),
            "kN.m" | "kN*m" => return Some(Self::KNm),
            "N.m/rad" | "N*m/rad" => return Some(Self::NmPerRad),
            "kN.m/rad" | "kN*m/rad" => return Some(Self::KNmPerRad),
            "N.m/m" | "N*m/m" => return Some(Self::NmPerM),
            "kN.m/m" | "kN*m/m" => return Some(Self::KNmPerM),
            "kg.m2" | "kg*m^2" | "kg·m^2" => return Some(Self::KgM2),
            "1/degC" => return Some(Self::PerDegC),
            "1" | "ratio" | "unitless" => return Some(Self::Dimensionless),
            _ => {}
        }
        [
            Self::M,
            Self::Mm,
            Self::Cm,
            Self::M2,
            Self::Mm2,
            Self::M3,
            Self::Mm3,
            Self::M4,
            Self::Cm4,
            Self::Mm4,
            Self::G,
            Self::Kg,
            Self::Tonne,
            Self::N,
            Self::KN,
            Self::NPerM,
            Self::KNPerM,
            Self::StiffnessNPerM,
            Self::StiffnessKNPerM,
            Self::Nm,
            Self::KNm,
            Self::NmPerM,
            Self::KNmPerM,
            Self::Pa,
            Self::KPa,
            Self::MPa,
            Self::NPerM2,
            Self::KNPerM2,
            Self::NM3,
            Self::KNM3,
            Self::KgM3,
            Self::KgM2,
            Self::Rad,
            Self::Mrad,
            Self::Deg,
            Self::Mps2,
            Self::StandardGravityG,
            Self::Gal,
            Self::NmPerRad,
            Self::KNmPerRad,
            Self::K,
            Self::DegC,
            Self::DeltaK,
            Self::DeltaDegC,
            Self::PerK,
            Self::PerDegC,
            Self::PerS,
            Self::RayleighS,
            Self::S,
            Self::Ms,
            Self::Hz,
            Self::RadPerS,
            Self::Mps,
            Self::Mmps,
            Self::Dimensionless,
            Self::Percent,
        ]
        .into_iter()
        .find(|unit| unit.symbol() == trimmed)
    }

    /// Parses a unit symbol within an explicit physical dimension context.
    ///
    /// Disambiguates `"g"` between `Dimension::Mass` (grams, 0.001 kg) and
    /// `Dimension::Acceleration` (standard gravity g0, 9.80665 m/s²), `"N/m"`/`"kN/m"` between
    /// line load (`ForcePerLength`) and spring stiffness (`TranslationalStiffness`), and rejects
    /// cross-dimension units deterministically.
    pub fn parse_for_dimension(symbol: &str, expected: Dimension) -> Result<Self, UnitError> {
        let normalized = symbol.trim();
        let parsed = match (expected, normalized) {
            (Dimension::Acceleration, "m/s²" | "m/s^2" | "mps2") => Some(Self::Mps2),
            (Dimension::Acceleration, "g" | "g0" | "g₀" | "g_accel") => {
                Some(Self::StandardGravityG)
            }
            (Dimension::Acceleration, "cm/s²" | "cm/s^2" | "Gal" | "gal") => Some(Self::Gal),
            (Dimension::TranslationalStiffness, "N/m") => Some(Self::StiffnessNPerM),
            (Dimension::TranslationalStiffness, "kN/m") => Some(Self::StiffnessKNPerM),
            (Dimension::RayleighStiffnessCoeff, "s" | "sec") => Some(Self::RayleighS),
            (Dimension::Time, "s" | "sec") => Some(Self::S),
            (Dimension::Time, "ms" | "msec") => Some(Self::Ms),
            (Dimension::Frequency, "Hz" | "hz" | "cps") => Some(Self::Hz),
            (Dimension::Frequency, "rad/s" | "rad_s") => Some(Self::RadPerS),
            (Dimension::Velocity, "m/s" | "mps") => Some(Self::Mps),
            (Dimension::Velocity, "mm/s" | "mmps") => Some(Self::Mmps),
            (Dimension::Temperature, "C" | "degC" | "°C") => Some(Self::DegC),
            (Dimension::Temperature, "K") => Some(Self::K),
            (Dimension::TemperatureDelta, "C" | "degC" | "°C" | "Δ°C" | "delta_C") => {
                Some(Self::DeltaDegC)
            }
            (Dimension::TemperatureDelta, "K" | "ΔK" | "delta_K") => Some(Self::DeltaK),
            (Dimension::ThermalExpansion, "1/C" | "1/degC" | "1/°C") => Some(Self::PerDegC),
            _ => Self::parse(normalized),
        };
        match parsed {
            Some(unit) if unit.dimension() == expected => Ok(unit),
            Some(unit) => Err(UnitError::IncompatibleConversion {
                from: format!("{} ({:?})", unit.symbol(), unit.dimension()),
                to: format!("{expected:?}"),
            }),
            None => Err(UnitError::IncompatibleConversion {
                from: normalized.to_string(),
                to: format!("{expected:?}"),
            }),
        }
    }

    pub fn dimension(self) -> Dimension {
        match self {
            Self::M | Self::Mm | Self::Cm => Dimension::Length,
            Self::M2 | Self::Mm2 => Dimension::Area,
            Self::M3 | Self::Mm3 => Dimension::Volume,
            Self::M4 | Self::Cm4 | Self::Mm4 => Dimension::SecondMomentOfArea,
            Self::G | Self::Kg | Self::Tonne => Dimension::Mass,
            Self::N | Self::KN => Dimension::Force,
            Self::NPerM | Self::KNPerM => Dimension::ForcePerLength,
            Self::StiffnessNPerM | Self::StiffnessKNPerM => Dimension::TranslationalStiffness,
            Self::Nm | Self::KNm => Dimension::Moment,
            Self::NmPerM | Self::KNmPerM => Dimension::MomentPerLength,
            Self::Pa | Self::KPa | Self::MPa => Dimension::Stress,
            Self::NPerM2 | Self::KNPerM2 => Dimension::Pressure,
            Self::NM3 | Self::KNM3 => Dimension::SpecificWeight,
            Self::KgM3 => Dimension::Density,
            Self::KgM2 => Dimension::RotationalInertia,
            Self::Rad | Self::Mrad | Self::Deg => Dimension::Angle,
            Self::Mps2 | Self::StandardGravityG | Self::Gal => Dimension::Acceleration,
            Self::NmPerRad | Self::KNmPerRad => Dimension::RotationalStiffness,
            Self::K | Self::DegC => Dimension::Temperature,
            Self::DeltaK | Self::DeltaDegC => Dimension::TemperatureDelta,
            Self::PerK | Self::PerDegC => Dimension::ThermalExpansion,
            Self::PerS => Dimension::RayleighMassCoeff,
            Self::RayleighS => Dimension::RayleighStiffnessCoeff,
            Self::S | Self::Ms => Dimension::Time,
            Self::Hz | Self::RadPerS => Dimension::Frequency,
            Self::Mps | Self::Mmps => Dimension::Velocity,
            Self::Dimensionless | Self::Percent => Dimension::Dimensionless,
        }
    }

    fn to_base_factor(self) -> f64 {
        match self {
            Self::M
            | Self::M2
            | Self::M3
            | Self::M4
            | Self::Kg
            | Self::N
            | Self::NPerM
            | Self::StiffnessNPerM
            | Self::Nm
            | Self::NmPerM
            | Self::Pa
            | Self::NPerM2
            | Self::NM3
            | Self::KgM3
            | Self::KgM2
            | Self::Rad
            | Self::Mps2
            | Self::NmPerRad
            | Self::K
            | Self::DegC
            | Self::DeltaK
            | Self::DeltaDegC
            | Self::PerK
            | Self::PerDegC
            | Self::PerS
            | Self::RayleighS
            | Self::S
            | Self::Hz
            | Self::Mps
            | Self::Dimensionless => 1.0,
            Self::Mm | Self::Ms | Self::Mmps => 0.001,
            Self::Cm => 0.01,
            Self::Mm2 => 1e-6,
            Self::Mm3 => 1e-9,
            Self::Cm4 => 1e-8,
            Self::Mm4 => 1e-12,
            Self::G => 0.001,
            Self::Tonne => 1000.0,
            Self::KN
            | Self::KNPerM
            | Self::StiffnessKNPerM
            | Self::KNm
            | Self::KNmPerM
            | Self::KPa
            | Self::KNPerM2
            | Self::KNM3
            | Self::KNmPerRad => 1000.0,
            Self::MPa => 1_000_000.0,
            Self::Mrad => 0.001,
            Self::Deg => std::f64::consts::PI / 180.0,
            Self::StandardGravityG => STANDARD_GRAVITY_M_S2,
            Self::Gal => 0.01,
            Self::RadPerS => 1.0 / (2.0 * std::f64::consts::PI),
            Self::Percent => 0.01,
        }
    }

    fn to_base_offset(self) -> f64 {
        match self {
            Self::DegC => CELSIUS_TO_KELVIN_OFFSET,
            _ => 0.0,
        }
    }

    pub fn is_affine(self) -> bool {
        matches!(self, Self::K | Self::DegC)
    }

    pub fn convert(self, value: f64, target: Self) -> Result<f64, UnitError> {
        if !value.is_finite() {
            return Err(UnitError::NonFiniteValue(value));
        }
        if self.dimension() != target.dimension() {
            return Err(UnitError::IncompatibleConversion {
                from: self.symbol().into(),
                to: target.symbol().into(),
            });
        }
        let converted = if self.is_affine() || target.is_affine() {
            let kelvin = value * self.to_base_factor() + self.to_base_offset();
            if kelvin < 0.0 {
                return Err(UnitError::PhysicalBoundViolation(format!(
                    "Absolute temperature {} K is below absolute zero (0 K)",
                    kelvin
                )));
            }
            (kelvin - target.to_base_offset()) / target.to_base_factor()
        } else {
            value * self.to_base_factor() / target.to_base_factor()
        };
        if converted.is_finite() {
            Ok(converted)
        } else {
            Err(UnitError::NonFiniteConversion)
        }
    }

    /// Returns SI base exponents `[length_m, mass_kg, time_s, temp_k, angle_rad]` and the
    /// multiplicative factor converting a value in `self` to coherent base SI units.
    ///
    /// Fails closed for affine temperature units (`°C`) which cannot legally participate in
    /// linear algebraic scaling (`A * x = b`).
    pub fn algebraic_si_exponents_and_scale(self) -> Result<([i8; 5], f64), UnitError> {
        if self.is_affine() && matches!(self, Self::DegC) {
            return Err(UnitError::PhysicalBoundViolation(
                "Affine temperature unit '°C' cannot be used in linear algebraic equations; use 'K'"
                    .to_string(),
            ));
        }
        let exps = match self {
            Self::M | Self::Mm | Self::Cm => [1, 0, 0, 0, 0],
            Self::M2 | Self::Mm2 => [2, 0, 0, 0, 0],
            Self::M3 | Self::Mm3 => [3, 0, 0, 0, 0],
            Self::M4 | Self::Cm4 | Self::Mm4 => [4, 0, 0, 0, 0],
            Self::G | Self::Kg | Self::Tonne => [0, 1, 0, 0, 0],
            Self::N | Self::KN => [1, 1, -2, 0, 0],
            Self::NPerM | Self::KNPerM | Self::StiffnessNPerM | Self::StiffnessKNPerM => {
                [0, 1, -2, 0, 0]
            }
            Self::Nm | Self::KNm => [2, 1, -2, 0, 0],
            Self::NmPerM | Self::KNmPerM => [1, 1, -2, 0, 0],
            Self::Pa | Self::KPa | Self::MPa | Self::NPerM2 | Self::KNPerM2 => [-1, 1, -2, 0, 0],
            Self::NM3 | Self::KNM3 => [-2, 1, -2, 0, 0],
            Self::KgM3 => [-3, 1, 0, 0, 0],
            Self::KgM2 => [2, 1, 0, 0, 0],
            Self::Rad | Self::Mrad | Self::Deg => [0, 0, 0, 0, 1],
            Self::Mps2 | Self::StandardGravityG | Self::Gal => [1, 0, -2, 0, 0],
            Self::NmPerRad | Self::KNmPerRad => [2, 1, -2, 0, -1],
            Self::K | Self::DegC | Self::DeltaK | Self::DeltaDegC => [0, 0, 0, 1, 0],
            Self::PerK | Self::PerDegC => [0, 0, 0, -1, 0],
            Self::PerS | Self::Hz => [0, 0, -1, 0, 0],
            Self::RadPerS => [0, 0, -1, 0, 1],
            Self::RayleighS | Self::S | Self::Ms => [0, 0, 1, 0, 0],
            Self::Mps | Self::Mmps => [1, 0, -1, 0, 0],
            Self::Dimensionless | Self::Percent => [0, 0, 0, 0, 0],
        };
        let scale = match self {
            // RadPerS converts to base SI rad/s with unit scale (while to_base_factor converts to Hz).
            Self::RadPerS => 1.0,
            _ => self.to_base_factor(),
        };
        Ok((exps, scale))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct QuantityValue {
    value: f64,
    unit: EngineeringUnit,
}

impl QuantityValue {
    pub fn new(value: f64, unit: EngineeringUnit) -> Result<Self, UnitError> {
        if !value.is_finite() {
            return Err(UnitError::NonFiniteValue(value));
        }
        if unit.is_affine() {
            let kelvin = value * unit.to_base_factor() + unit.to_base_offset();
            if kelvin < 0.0 {
                return Err(UnitError::PhysicalBoundViolation(format!(
                    "Absolute temperature {} K is below absolute zero (0 K)",
                    kelvin
                )));
            }
        }
        Ok(Self { value, unit })
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    pub fn unit(&self) -> EngineeringUnit {
        self.unit
    }

    pub fn convert_to(&self, unit: EngineeringUnit) -> Result<Self, UnitError> {
        Self::new(self.unit.convert(self.value, unit)?, unit)
    }

    pub fn try_add(&self, rhs: &Self) -> Result<Self, UnitError> {
        if self.unit.is_affine() || rhs.unit.is_affine() {
            return Err(UnitError::PhysicalBoundViolation(format!(
                "Cannot directly add affine temperature quantities ({} + {})",
                self.unit.symbol(),
                rhs.unit.symbol()
            )));
        }
        if self.unit.dimension() != rhs.unit.dimension() {
            return Err(UnitError::IncompatibleConversion {
                from: self.unit.symbol().into(),
                to: rhs.unit.symbol().into(),
            });
        }
        let right = rhs.convert_to(self.unit)?.value;
        let result = self.value + right;
        if !result.is_finite() {
            return Err(UnitError::ArithmeticOverflow);
        }
        if self.value != 0.0 && right != 0.0 && result == 0.0 {
            return Err(UnitError::ArithmeticUnderflow);
        }
        Self::new(result, self.unit)
    }

    pub fn rounded(&self, decimal_places: u32) -> Result<Self, UnitError> {
        let factor = 10_f64.powi(i32::try_from(decimal_places).unwrap_or(i32::MAX));
        if !factor.is_finite() || factor == 0.0 {
            return Err(UnitError::NonFiniteConversion);
        }
        Self::new((self.value * factor).round() / factor, self.unit)
    }
}

#[derive(Deserialize)]
struct RawQuantityValue {
    value: f64,
    unit: EngineeringUnit,
}

impl<'de> Deserialize<'de> for QuantityValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawQuantityValue::deserialize(deserializer)?;
        Self::new(raw.value, raw.unit).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TableProvenance {
    pub project_id: Option<String>,
    pub project_revision: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SourceCoordinate {
    pub worksheet: String,
    pub row: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum TableCellValue {
    Empty,
    Text(String),
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Quantity(QuantityValue),
}

impl TableCellValue {
    fn data_type(&self) -> TableDataType {
        match self {
            Self::Empty => TableDataType::Optional,
            Self::Text(_) => TableDataType::Text,
            Self::Boolean(_) => TableDataType::Boolean,
            Self::Integer(_) => TableDataType::Integer,
            Self::Number(_) => TableDataType::Number,
            Self::Quantity(quantity) => TableDataType::Quantity(quantity.unit()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum TableDataType {
    Text,
    Boolean,
    Integer,
    Number,
    Quantity(EngineeringUnit),
    Optional,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TableColumn {
    pub id: String,
    pub name: String,
    pub data_type: TableDataType,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TableCell {
    pub value: TableCellValue,
    pub source: Option<SourceCoordinate>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TableRow {
    pub id: String,
    pub cells: Vec<TableCell>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TableDefinition {
    pub id: String,
    pub name: String,
    pub worksheet: String,
    pub columns: Vec<TableColumn>,
    pub provenance: Option<TableProvenance>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EngineeringTable {
    pub definition: TableDefinition,
    pub rows: Vec<TableRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableDiagnosticCode {
    EmptyColumnId,
    DuplicateColumnId,
    EmptyRowId,
    DuplicateRowId,
    WrongCellCount,
    MissingRequiredValue,
    InvalidCellType,
    NonFiniteNumber,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableDiagnostic {
    pub code: TableDiagnosticCode,
    pub row_id: Option<String>,
    pub column_id: Option<String>,
    pub message: String,
}

impl EngineeringTable {
    pub fn new(definition: TableDefinition) -> Self {
        Self {
            definition,
            rows: Vec::new(),
        }
    }

    pub fn add_row(&mut self, row: TableRow) {
        self.rows.push(row);
    }

    pub fn validate(&self) -> Vec<TableDiagnostic> {
        let mut diagnostics = Vec::new();
        let mut column_ids = BTreeSet::new();
        for column in &self.definition.columns {
            if column.id.trim().is_empty() {
                diagnostics.push(TableDiagnostic {
                    code: TableDiagnosticCode::EmptyColumnId,
                    row_id: None,
                    column_id: Some(column.id.clone()),
                    message: "column id cannot be empty".into(),
                });
            }
            if !column_ids.insert(&column.id) {
                diagnostics.push(TableDiagnostic {
                    code: TableDiagnosticCode::DuplicateColumnId,
                    row_id: None,
                    column_id: Some(column.id.clone()),
                    message: "column id must be unique".into(),
                });
            }
        }
        let mut row_ids = BTreeSet::new();
        for row in &self.rows {
            if row.id.trim().is_empty() {
                diagnostics.push(TableDiagnostic {
                    code: TableDiagnosticCode::EmptyRowId,
                    row_id: Some(row.id.clone()),
                    column_id: None,
                    message: "row id cannot be empty".into(),
                });
            }
            if !row_ids.insert(&row.id) {
                diagnostics.push(TableDiagnostic {
                    code: TableDiagnosticCode::DuplicateRowId,
                    row_id: Some(row.id.clone()),
                    column_id: None,
                    message: "row id must be unique".into(),
                });
            }
            if row.cells.len() != self.definition.columns.len() {
                diagnostics.push(TableDiagnostic {
                    code: TableDiagnosticCode::WrongCellCount,
                    row_id: Some(row.id.clone()),
                    column_id: None,
                    message: "row cell count does not match table columns".into(),
                });
                continue;
            }
            for (column, cell) in self.definition.columns.iter().zip(&row.cells) {
                if matches!(cell.value, TableCellValue::Empty) {
                    if column.required {
                        diagnostics.push(TableDiagnostic {
                            code: TableDiagnosticCode::MissingRequiredValue,
                            row_id: Some(row.id.clone()),
                            column_id: Some(column.id.clone()),
                            message: "required value is missing".into(),
                        });
                    }
                    continue;
                }
                let non_finite = match &cell.value {
                    TableCellValue::Number(value) => !value.is_finite(),
                    TableCellValue::Quantity(quantity) => !quantity.value().is_finite(),
                    _ => false,
                };
                if non_finite {
                    diagnostics.push(TableDiagnostic {
                        code: TableDiagnosticCode::NonFiniteNumber,
                        row_id: Some(row.id.clone()),
                        column_id: Some(column.id.clone()),
                        message: "numeric value must be finite".into(),
                    });
                }
                let actual = cell.value.data_type();
                let compatible = matches!(column.data_type, TableDataType::Optional)
                    || actual == column.data_type;
                if !compatible {
                    diagnostics.push(TableDiagnostic {
                        code: TableDiagnosticCode::InvalidCellType,
                        row_id: Some(row.id.clone()),
                        column_id: Some(column.id.clone()),
                        message: format!("expected {:?}, found {:?}", column.data_type, actual),
                    });
                }
            }
        }
        diagnostics
    }
}
