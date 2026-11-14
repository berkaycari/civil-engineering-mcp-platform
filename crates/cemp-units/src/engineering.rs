use crate::{Dimension, UnitError, STANDARD_GRAVITY_M_S2};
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
    G,
    Kg,
    Tonne,
    N,
    KN,
    NPerM,
    KNPerM,
    Nm,
    KNm,
    NM3,
    KNM3,
    KgM3,
    Rad,
    Mrad,
    Deg,
    Mps2,
    StandardGravityG,
    Gal,
    NmPerRad,
    KNmPerRad,
    S,
    Ms,
    Hz,
    RadPerS,
    Mps,
    Mmps,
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
            Self::G => "g",
            Self::Kg => "kg",
            Self::Tonne => "t",
            Self::N => "N",
            Self::KN => "kN",
            Self::NPerM => "N/m",
            Self::KNPerM => "kN/m",
            Self::Nm => "N·m",
            Self::KNm => "kN·m",
            Self::NM3 => "N/m³",
            Self::KNM3 => "kN/m³",
            Self::KgM3 => "kg/m³",
            Self::Rad => "rad",
            Self::Mrad => "mrad",
            Self::Deg => "deg",
            Self::Mps2 => "m/s²",
            Self::StandardGravityG => "g₀",
            Self::Gal => "cm/s²",
            Self::NmPerRad => "N·m/rad",
            Self::KNmPerRad => "kN·m/rad",
            Self::S => "s",
            Self::Ms => "ms",
            Self::Hz => "Hz",
            Self::RadPerS => "rad/s",
            Self::Mps => "m/s",
            Self::Mmps => "mm/s",
        }
    }

    pub fn parse(symbol: &str) -> Option<Self> {
        [
            Self::M,
            Self::Mm,
            Self::Cm,
            Self::M2,
            Self::Mm2,
            Self::M3,
            Self::Mm3,
            Self::G,
            Self::Kg,
            Self::Tonne,
            Self::N,
            Self::KN,
            Self::NPerM,
            Self::KNPerM,
            Self::Nm,
            Self::KNm,
            Self::NM3,
            Self::KNM3,
            Self::KgM3,
            Self::Rad,
            Self::Mrad,
            Self::Deg,
            Self::Mps2,
            Self::StandardGravityG,
            Self::Gal,
            Self::NmPerRad,
            Self::KNmPerRad,
            Self::S,
            Self::Ms,
            Self::Hz,
            Self::RadPerS,
            Self::Mps,
            Self::Mmps,
        ]
        .into_iter()
        .find(|unit| unit.symbol() == symbol)
    }

    /// Parses a unit symbol within an explicit physical dimension context.
    ///
    /// Disambiguates `"g"` between `Dimension::Mass` (grams, 0.001 kg) and
    /// `Dimension::Acceleration` (standard gravity g0, 9.80665 m/s²) and rejects
    /// cross-dimension units deterministically.
    pub fn parse_for_dimension(symbol: &str, expected: Dimension) -> Result<Self, UnitError> {
        let normalized = symbol.trim();
        let parsed = match (expected, normalized) {
            (Dimension::Acceleration, "m/s²" | "m/s^2" | "mps2") => Some(Self::Mps2),
            (Dimension::Acceleration, "g" | "g0" | "g₀" | "g_accel") => {
                Some(Self::StandardGravityG)
            }
            (Dimension::Acceleration, "cm/s²" | "cm/s^2" | "Gal" | "gal") => Some(Self::Gal),
            (Dimension::Time, "s" | "sec") => Some(Self::S),
            (Dimension::Time, "ms" | "msec") => Some(Self::Ms),
            (Dimension::Frequency, "Hz" | "hz" | "cps") => Some(Self::Hz),
            (Dimension::Frequency, "rad/s" | "rad_s") => Some(Self::RadPerS),
            (Dimension::Velocity, "m/s" | "mps") => Some(Self::Mps),
            (Dimension::Velocity, "mm/s" | "mmps") => Some(Self::Mmps),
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
            Self::G | Self::Kg | Self::Tonne => Dimension::Mass,
            Self::N | Self::KN => Dimension::Force,
            Self::NPerM | Self::KNPerM => Dimension::ForcePerLength,
            Self::Nm | Self::KNm => Dimension::Moment,
            Self::NM3 | Self::KNM3 => Dimension::SpecificWeight,
            Self::KgM3 => Dimension::Density,
            Self::Rad | Self::Mrad | Self::Deg => Dimension::Angle,
            Self::Mps2 | Self::StandardGravityG | Self::Gal => Dimension::Acceleration,
            Self::NmPerRad | Self::KNmPerRad => Dimension::RotationalStiffness,
            Self::S | Self::Ms => Dimension::Time,
            Self::Hz | Self::RadPerS => Dimension::Frequency,
            Self::Mps | Self::Mmps => Dimension::Velocity,
        }
    }

    fn to_base_factor(self) -> f64 {
        match self {
            Self::M
            | Self::M2
            | Self::M3
            | Self::Kg
            | Self::N
            | Self::NPerM
            | Self::Nm
            | Self::NM3
            | Self::KgM3
            | Self::Rad
            | Self::Mps2
            | Self::NmPerRad
            | Self::S
            | Self::Hz
            | Self::Mps => 1.0,
            Self::Mm | Self::Ms | Self::Mmps => 0.001,
            Self::Cm => 0.01,
            Self::Mm2 => 1e-6,
            Self::Mm3 => 1e-9,
            Self::G => 0.001,
            Self::Tonne => 1000.0,
            Self::KN | Self::KNPerM | Self::KNm | Self::KNM3 | Self::KNmPerRad => 1000.0,
            Self::Mrad => 0.001,
            Self::Deg => std::f64::consts::PI / 180.0,
            Self::StandardGravityG => STANDARD_GRAVITY_M_S2,
            Self::Gal => 0.01,
            Self::RadPerS => 1.0 / (2.0 * std::f64::consts::PI),
        }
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
        let converted = value * self.to_base_factor() / target.to_base_factor();
        if converted.is_finite() {
            Ok(converted)
        } else {
            Err(UnitError::NonFiniteConversion)
        }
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
