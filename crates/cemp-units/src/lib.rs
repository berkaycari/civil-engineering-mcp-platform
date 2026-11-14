//! # CEMP Units
//!
//! Strongly typed, deterministic engineering quantities and units for civil and
//! structural engineering automation. Prevents raw dimensionless numbers across
//! adapter and domain boundaries.
//!
//! Physical dimensions are verified at **compile-time** using associated types and
//! trait bounds, preventing invalid conversions even in release builds.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::marker::PhantomData;
use std::ops::{Add, Div, Mul, Sub};
use thiserror::Error;

pub mod engineering;
pub use engineering::{
    EngineeringTable, EngineeringUnit, QuantityValue, SourceCoordinate, TableCell, TableCellValue,
    TableColumn, TableDataType, TableDefinition, TableDiagnostic, TableDiagnosticCode,
    TableProvenance, TableRow,
};

#[derive(Error, Debug, PartialEq)]
pub enum UnitError {
    #[error("Incompatible unit conversion from {from} to {to}")]
    IncompatibleConversion { from: String, to: String },
    #[error("Value must be non-negative for this physical quantity: {0}")]
    NegativeValue(f64),
    #[error("Division by zero in physical quantity calculation")]
    DivisionByZero,
    #[error("quantity value must be finite: {0}")]
    NonFiniteValue(f64),
    #[error("quantity conversion produced a non-finite value")]
    NonFiniteConversion,
    #[error("quantity arithmetic overflowed or produced a non-finite result")]
    ArithmeticOverflow,
    #[error("quantity arithmetic underflowed to zero")]
    ArithmeticUnderflow,
}

/// Runtime representation of physical dimension for serialization and reflection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dimension {
    Length,
    Area,
    Volume,
    Mass,
    Force,
    ForcePerLength,
    Moment,
    Stress,
    SecondMomentOfArea,
    SpecificWeight,
    Density,
    Angle,
    Acceleration,
    RotationalStiffness,
    Time,
    Frequency,
    Velocity,
}

/// Marker trait representing a physical dimension at compile time.
pub trait PhysicalDimension: Copy + Clone + PartialEq + Eq + fmt::Debug + 'static {
    fn dimension_type() -> Dimension;
    fn dimension_name() -> &'static str;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LengthDimension;
impl PhysicalDimension for LengthDimension {
    fn dimension_type() -> Dimension {
        Dimension::Length
    }
    fn dimension_name() -> &'static str {
        "Length"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AreaDimension;
impl PhysicalDimension for AreaDimension {
    fn dimension_type() -> Dimension {
        Dimension::Area
    }
    fn dimension_name() -> &'static str {
        "Area"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VolumeDimension;
impl PhysicalDimension for VolumeDimension {
    fn dimension_type() -> Dimension {
        Dimension::Volume
    }
    fn dimension_name() -> &'static str {
        "Volume"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MassDimension;
impl PhysicalDimension for MassDimension {
    fn dimension_type() -> Dimension {
        Dimension::Mass
    }
    fn dimension_name() -> &'static str {
        "Mass"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ForceDimension;
impl PhysicalDimension for ForceDimension {
    fn dimension_type() -> Dimension {
        Dimension::Force
    }
    fn dimension_name() -> &'static str {
        "Force"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ForcePerLengthDimension;
impl PhysicalDimension for ForcePerLengthDimension {
    fn dimension_type() -> Dimension {
        Dimension::ForcePerLength
    }
    fn dimension_name() -> &'static str {
        "ForcePerLength"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MomentDimension;
impl PhysicalDimension for MomentDimension {
    fn dimension_type() -> Dimension {
        Dimension::Moment
    }
    fn dimension_name() -> &'static str {
        "Moment"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StressDimension;
impl PhysicalDimension for StressDimension {
    fn dimension_type() -> Dimension {
        Dimension::Stress
    }
    fn dimension_name() -> &'static str {
        "Stress"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SecondMomentOfAreaDimension;
impl PhysicalDimension for SecondMomentOfAreaDimension {
    fn dimension_type() -> Dimension {
        Dimension::SecondMomentOfArea
    }
    fn dimension_name() -> &'static str {
        "SecondMomentOfArea"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpecificWeightDimension;
impl PhysicalDimension for SpecificWeightDimension {
    fn dimension_type() -> Dimension {
        Dimension::SpecificWeight
    }
    fn dimension_name() -> &'static str {
        "SpecificWeight"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DensityDimension;
impl PhysicalDimension for DensityDimension {
    fn dimension_type() -> Dimension {
        Dimension::Density
    }
    fn dimension_name() -> &'static str {
        "Density"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AngleDimension;
impl PhysicalDimension for AngleDimension {
    fn dimension_type() -> Dimension {
        Dimension::Angle
    }
    fn dimension_name() -> &'static str {
        "Angle"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AccelerationDimension;
impl PhysicalDimension for AccelerationDimension {
    fn dimension_type() -> Dimension {
        Dimension::Acceleration
    }
    fn dimension_name() -> &'static str {
        "Acceleration"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RotationalStiffnessDimension;
impl PhysicalDimension for RotationalStiffnessDimension {
    fn dimension_type() -> Dimension {
        Dimension::RotationalStiffness
    }
    fn dimension_name() -> &'static str {
        "RotationalStiffness"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeDimension;
impl PhysicalDimension for TimeDimension {
    fn dimension_type() -> Dimension {
        Dimension::Time
    }
    fn dimension_name() -> &'static str {
        "Time"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrequencyDimension;
impl PhysicalDimension for FrequencyDimension {
    fn dimension_type() -> Dimension {
        Dimension::Frequency
    }
    fn dimension_name() -> &'static str {
        "Frequency"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VelocityDimension;
impl PhysicalDimension for VelocityDimension {
    fn dimension_type() -> Dimension {
        Dimension::Velocity
    }
    fn dimension_name() -> &'static str {
        "Velocity"
    }
}

/// Marker trait for an engineering unit bound to a specific compile-time PhysicalDimension.
pub trait Unit: Copy + Clone + PartialEq + fmt::Debug + 'static {
    type Dimension: PhysicalDimension;

    fn symbol() -> &'static str;
    /// Multiplier to convert 1 unit into the base SI unit (m, N, Pa, etc.)
    fn to_base_factor() -> f64;
    fn dimension() -> Dimension {
        Self::Dimension::dimension_type()
    }
}

// -----------------------------------------------------------------------------
// Length Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Meter;
impl Unit for Meter {
    type Dimension = LengthDimension;
    fn symbol() -> &'static str {
        "m"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Centimeter;
impl Unit for Centimeter {
    type Dimension = LengthDimension;
    fn symbol() -> &'static str {
        "cm"
    }
    fn to_base_factor() -> f64 {
        0.01
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Millimeter;
impl Unit for Millimeter {
    type Dimension = LengthDimension;
    fn symbol() -> &'static str {
        "mm"
    }
    fn to_base_factor() -> f64 {
        0.001
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Inch;
impl Unit for Inch {
    type Dimension = LengthDimension;
    fn symbol() -> &'static str {
        "in"
    }
    fn to_base_factor() -> f64 {
        0.0254
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Foot;
impl Unit for Foot {
    type Dimension = LengthDimension;
    fn symbol() -> &'static str {
        "ft"
    }
    fn to_base_factor() -> f64 {
        0.3048
    }
}

// -----------------------------------------------------------------------------
// Area Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SquareMeter;
impl Unit for SquareMeter {
    type Dimension = AreaDimension;
    fn symbol() -> &'static str {
        "m²"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SquareMillimeter;
impl Unit for SquareMillimeter {
    type Dimension = AreaDimension;
    fn symbol() -> &'static str {
        "mm²"
    }
    fn to_base_factor() -> f64 {
        1e-6
    }
}

// -----------------------------------------------------------------------------
// Volume Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CubicMeter;
impl Unit for CubicMeter {
    type Dimension = VolumeDimension;
    fn symbol() -> &'static str {
        "m³"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CubicMillimeter;
impl Unit for CubicMillimeter {
    type Dimension = VolumeDimension;
    fn symbol() -> &'static str {
        "mm³"
    }

    fn to_base_factor() -> f64 {
        1e-9
    }
}

// -----------------------------------------------------------------------------
// Mass Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gram;
impl Unit for Gram {
    type Dimension = MassDimension;
    fn symbol() -> &'static str {
        "g"
    }
    fn to_base_factor() -> f64 {
        0.001
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Kilogram;
impl Unit for Kilogram {
    type Dimension = MassDimension;
    fn symbol() -> &'static str {
        "kg"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tonne;
impl Unit for Tonne {
    type Dimension = MassDimension;
    fn symbol() -> &'static str {
        "t"
    }
    fn to_base_factor() -> f64 {
        1000.0
    }
}

// -----------------------------------------------------------------------------
// Force Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Newton;
impl Unit for Newton {
    type Dimension = ForceDimension;
    fn symbol() -> &'static str {
        "N"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Kilonewton;
impl Unit for Kilonewton {
    type Dimension = ForceDimension;
    fn symbol() -> &'static str {
        "kN"
    }
    fn to_base_factor() -> f64 {
        1000.0
    }
}

// -----------------------------------------------------------------------------
// Force Per Length Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NewtonPerMeter;
impl Unit for NewtonPerMeter {
    type Dimension = ForcePerLengthDimension;
    fn symbol() -> &'static str {
        "N/m"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KilonewtonPerMeter;
impl Unit for KilonewtonPerMeter {
    type Dimension = ForcePerLengthDimension;
    fn symbol() -> &'static str {
        "kN/m"
    }
    fn to_base_factor() -> f64 {
        1000.0
    }
}

// -----------------------------------------------------------------------------
// Moment Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NewtonMeter;
impl Unit for NewtonMeter {
    type Dimension = MomentDimension;
    fn symbol() -> &'static str {
        "N·m"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KilonewtonMeter;
impl Unit for KilonewtonMeter {
    type Dimension = MomentDimension;
    fn symbol() -> &'static str {
        "kN·m"
    }
    fn to_base_factor() -> f64 {
        1000.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NewtonMillimeter;
impl Unit for NewtonMillimeter {
    type Dimension = MomentDimension;
    fn symbol() -> &'static str {
        "N·mm"
    }
    fn to_base_factor() -> f64 {
        0.001
    }
}

// -----------------------------------------------------------------------------
// Stress / Pressure Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pascal;
impl Unit for Pascal {
    type Dimension = StressDimension;
    fn symbol() -> &'static str {
        "Pa"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KiloPascal;
impl Unit for KiloPascal {
    type Dimension = StressDimension;
    fn symbol() -> &'static str {
        "kPa"
    }
    fn to_base_factor() -> f64 {
        1000.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MegaPascal;
impl Unit for MegaPascal {
    type Dimension = StressDimension;
    fn symbol() -> &'static str {
        "MPa"
    }
    fn to_base_factor() -> f64 {
        1_000_000.0
    }
}

// -----------------------------------------------------------------------------
// Second Moment of Area Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Meter4;
impl Unit for Meter4 {
    type Dimension = SecondMomentOfAreaDimension;
    fn symbol() -> &'static str {
        "m⁴"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Millimeter4;
impl Unit for Millimeter4 {
    type Dimension = SecondMomentOfAreaDimension;
    fn symbol() -> &'static str {
        "mm⁴"
    }
    fn to_base_factor() -> f64 {
        1e-12
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Centimeter4;
impl Unit for Centimeter4 {
    type Dimension = SecondMomentOfAreaDimension;
    fn symbol() -> &'static str {
        "cm⁴"
    }
    fn to_base_factor() -> f64 {
        1e-8
    }
}

// -----------------------------------------------------------------------------
// Specific Weight Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NewtonPerCubicMeter;
impl Unit for NewtonPerCubicMeter {
    type Dimension = SpecificWeightDimension;
    fn symbol() -> &'static str {
        "N/m³"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KilonewtonPerCubicMeter;
impl Unit for KilonewtonPerCubicMeter {
    type Dimension = SpecificWeightDimension;
    fn symbol() -> &'static str {
        "kN/m³"
    }
    fn to_base_factor() -> f64 {
        1000.0
    }
}

// -----------------------------------------------------------------------------
// Density Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KilogramPerCubicMeter;
impl Unit for KilogramPerCubicMeter {
    type Dimension = DensityDimension;
    fn symbol() -> &'static str {
        "kg/m³"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GramPerCubicCentimeter;
impl Unit for GramPerCubicCentimeter {
    type Dimension = DensityDimension;
    fn symbol() -> &'static str {
        "g/cm³"
    }
    fn to_base_factor() -> f64 {
        1000.0
    }
}

// -----------------------------------------------------------------------------
// Angle Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Radian;
impl Unit for Radian {
    type Dimension = AngleDimension;
    fn symbol() -> &'static str {
        "rad"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Milliradian;
impl Unit for Milliradian {
    type Dimension = AngleDimension;
    fn symbol() -> &'static str {
        "mrad"
    }
    fn to_base_factor() -> f64 {
        0.001
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Degree;
impl Unit for Degree {
    type Dimension = AngleDimension;
    fn symbol() -> &'static str {
        "deg"
    }
    fn to_base_factor() -> f64 {
        std::f64::consts::PI / 180.0
    }
}

// -----------------------------------------------------------------------------
// Acceleration Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MeterPerSecondSquared;
impl Unit for MeterPerSecondSquared {
    type Dimension = AccelerationDimension;
    fn symbol() -> &'static str {
        "m/s²"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StandardGravityG;
impl Unit for StandardGravityG {
    type Dimension = AccelerationDimension;
    fn symbol() -> &'static str {
        "g₀"
    }
    fn to_base_factor() -> f64 {
        STANDARD_GRAVITY_M_S2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gal;
impl Unit for Gal {
    type Dimension = AccelerationDimension;
    fn symbol() -> &'static str {
        "cm/s²"
    }
    fn to_base_factor() -> f64 {
        0.01
    }
}

// -----------------------------------------------------------------------------
// Rotational Stiffness Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NewtonMeterPerRadian;
impl Unit for NewtonMeterPerRadian {
    type Dimension = RotationalStiffnessDimension;
    fn symbol() -> &'static str {
        "N·m/rad"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KilonewtonMeterPerRadian;
impl Unit for KilonewtonMeterPerRadian {
    type Dimension = RotationalStiffnessDimension;
    fn symbol() -> &'static str {
        "kN·m/rad"
    }
    fn to_base_factor() -> f64 {
        1000.0
    }
}

// -----------------------------------------------------------------------------
// Time, Frequency & Velocity Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Second;
impl Unit for Second {
    type Dimension = TimeDimension;
    fn symbol() -> &'static str {
        "s"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Millisecond;
impl Unit for Millisecond {
    type Dimension = TimeDimension;
    fn symbol() -> &'static str {
        "ms"
    }
    fn to_base_factor() -> f64 {
        0.001
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hertz;
impl Unit for Hertz {
    type Dimension = FrequencyDimension;
    fn symbol() -> &'static str {
        "Hz"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RadiansPerSecond;
impl Unit for RadiansPerSecond {
    type Dimension = FrequencyDimension;
    fn symbol() -> &'static str {
        "rad/s"
    }
    fn to_base_factor() -> f64 {
        1.0 / (2.0 * std::f64::consts::PI)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MeterPerSecond;
impl Unit for MeterPerSecond {
    type Dimension = VelocityDimension;
    fn symbol() -> &'static str {
        "m/s"
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MillimeterPerSecond;
impl Unit for MillimeterPerSecond {
    type Dimension = VelocityDimension;
    fn symbol() -> &'static str {
        "mm/s"
    }
    fn to_base_factor() -> f64 {
        0.001
    }
}

// -----------------------------------------------------------------------------
// Generic Quantity Type
// -----------------------------------------------------------------------------

/// A dimension-safe physical quantity with an explicit unit.
#[derive(Clone, Copy, PartialEq)]
pub struct Quantity<U: Unit> {
    value: f64,
    _marker: PhantomData<U>,
}

impl<U: Unit> Quantity<U> {
    pub const fn new(value: f64) -> Self {
        Self {
            value,
            _marker: PhantomData,
        }
    }

    pub fn try_new(value: f64) -> Result<Self, UnitError> {
        if !value.is_finite() {
            return Err(UnitError::NonFiniteValue(value));
        }
        Ok(Self::new(value))
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    pub fn unit_symbol(&self) -> &'static str {
        U::symbol()
    }

    pub fn dimension(&self) -> Dimension {
        U::dimension()
    }

    pub fn dimension_name(&self) -> &'static str {
        U::Dimension::dimension_name()
    }

    pub fn is_finite(&self) -> bool {
        self.value.is_finite()
    }

    pub fn try_add(self, rhs: Self) -> Result<Self, UnitError> {
        Self::checked_binary(self.value, rhs.value, |left, right| left + right)
    }

    pub fn try_sub(self, rhs: Self) -> Result<Self, UnitError> {
        Self::checked_binary(self.value, rhs.value, |left, right| left - right)
    }

    pub fn try_mul_scalar(self, rhs: f64) -> Result<Self, UnitError> {
        if !rhs.is_finite() {
            return Err(UnitError::NonFiniteValue(rhs));
        }
        Self::checked_binary(self.value, rhs, |left, right| left * right)
    }

    pub fn try_div_scalar(self, rhs: f64) -> Result<Self, UnitError> {
        if !rhs.is_finite() {
            return Err(UnitError::NonFiniteValue(rhs));
        }
        if rhs == 0.0 {
            return Err(UnitError::DivisionByZero);
        }
        Self::checked_binary(self.value, rhs, |left, right| left / right)
    }

    pub fn try_div(self, rhs: Self) -> Result<f64, UnitError> {
        if !self.value.is_finite() {
            return Err(UnitError::NonFiniteValue(self.value));
        }
        if !rhs.value.is_finite() {
            return Err(UnitError::NonFiniteValue(rhs.value));
        }
        if rhs.value == 0.0 {
            return Err(UnitError::DivisionByZero);
        }
        let result = self.value / rhs.value;
        if !result.is_finite() {
            return Err(UnitError::ArithmeticOverflow);
        }
        if self.value != 0.0 && rhs.value != 0.0 && result == 0.0 {
            return Err(UnitError::ArithmeticUnderflow);
        }
        Ok(result)
    }

    fn checked_binary(
        left: f64,
        right: f64,
        operation: impl FnOnce(f64, f64) -> f64,
    ) -> Result<Self, UnitError> {
        if !left.is_finite() {
            return Err(UnitError::NonFiniteValue(left));
        }
        if !right.is_finite() {
            return Err(UnitError::NonFiniteValue(right));
        }
        let result = operation(left, right);
        if !result.is_finite() {
            return Err(UnitError::ArithmeticOverflow);
        }
        if left != 0.0 && right != 0.0 && result == 0.0 {
            return Err(UnitError::ArithmeticUnderflow);
        }
        Ok(Self::new(result))
    }

    pub fn try_to<Target>(&self) -> Result<Quantity<Target>, UnitError>
    where
        Target: Unit<Dimension = U::Dimension>,
    {
        if !self.value.is_finite() {
            return Err(UnitError::NonFiniteValue(self.value));
        }
        let target_value = self.value * U::to_base_factor() / Target::to_base_factor();
        Quantity::try_new(target_value).map_err(|error| match error {
            UnitError::NonFiniteValue(_) => UnitError::NonFiniteConversion,
            other => other,
        })
    }

    /// Converts to another unit of the same physical dimension.
    ///
    /// Compile-time safety: Attempting to convert to an incompatible dimension fails at compile time.
    ///
    /// ```compile_fail
    /// use cemp_units::{Length, ForceN};
    /// let l = Length::meters(5.0);
    /// let f: ForceN = l.to(); // Fails at compile-time: Length != Force
    /// ```
    pub fn to<Target>(&self) -> Quantity<Target>
    where
        Target: Unit<Dimension = U::Dimension>,
    {
        self.try_to()
            .expect("quantity conversion requires finite values and a finite result")
    }

    /// Checks if two quantities are approximately equal within absolute epsilon.
    pub fn approx_eq(&self, other: &Self, epsilon: f64) -> bool {
        (self.value - other.value).abs() <= epsilon
    }
}

impl<U: Unit> fmt::Debug for Quantity<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.4} {}", self.value, U::symbol())
    }
}

impl<U: Unit> fmt::Display for Quantity<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.value, U::symbol())
    }
}

// Legacy operators are retained for source compatibility. Validated engineering
// calculations should use the checked methods below instead.
// Arithmetic for Quantities of identical unit
impl<U: Unit> Add for Quantity<U> {
    type Output = Self;
    fn add(self, rhs: Self) -> Self::Output {
        Self::new(self.value + rhs.value)
    }
}

impl<U: Unit> Sub for Quantity<U> {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self::Output {
        Self::new(self.value - rhs.value)
    }
}

impl<U: Unit> Mul<f64> for Quantity<U> {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self::Output {
        Self::new(self.value * rhs)
    }
}

impl<U: Unit> Mul<Quantity<U>> for f64 {
    type Output = Quantity<U>;
    fn mul(self, rhs: Quantity<U>) -> Self::Output {
        Quantity::new(self * rhs.value)
    }
}

impl<U: Unit> Div<f64> for Quantity<U> {
    type Output = Self;
    fn div(self, rhs: f64) -> Self::Output {
        assert!(rhs != 0.0, "Physical quantity division by zero");
        Self::new(self.value / rhs)
    }
}

impl<U: Unit> Div for Quantity<U> {
    type Output = f64;
    fn div(self, rhs: Self) -> Self::Output {
        assert!(rhs.value != 0.0, "Physical quantity division by zero");
        self.value / rhs.value
    }
}

// Cross-dimensional physical multiplication and division
impl Mul<Quantity<Meter>> for Quantity<Meter> {
    type Output = Quantity<SquareMeter>;
    fn mul(self, rhs: Quantity<Meter>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<Millimeter>> for Quantity<Millimeter> {
    type Output = Quantity<SquareMillimeter>;
    fn mul(self, rhs: Quantity<Millimeter>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<Meter>> for Quantity<SquareMeter> {
    type Output = Quantity<CubicMeter>;
    fn mul(self, rhs: Quantity<Meter>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<SquareMeter>> for Quantity<Meter> {
    type Output = Quantity<CubicMeter>;
    fn mul(self, rhs: Quantity<SquareMeter>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<Millimeter>> for Quantity<SquareMillimeter> {
    type Output = Quantity<CubicMillimeter>;
    fn mul(self, rhs: Quantity<Millimeter>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<SquareMillimeter>> for Quantity<Millimeter> {
    type Output = Quantity<CubicMillimeter>;
    fn mul(self, rhs: Quantity<SquareMillimeter>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<Meter>> for Quantity<Kilonewton> {
    type Output = Quantity<KilonewtonMeter>;
    fn mul(self, rhs: Quantity<Meter>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<Kilonewton>> for Quantity<Meter> {
    type Output = Quantity<KilonewtonMeter>;
    fn mul(self, rhs: Quantity<Kilonewton>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<Meter>> for Quantity<Newton> {
    type Output = Quantity<NewtonMeter>;
    fn mul(self, rhs: Quantity<Meter>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<Newton>> for Quantity<Meter> {
    type Output = Quantity<NewtonMeter>;
    fn mul(self, rhs: Quantity<Newton>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<Millimeter>> for Quantity<Newton> {
    type Output = Quantity<NewtonMillimeter>;
    fn mul(self, rhs: Quantity<Millimeter>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Mul<Quantity<Newton>> for Quantity<Millimeter> {
    type Output = Quantity<NewtonMillimeter>;
    fn mul(self, rhs: Quantity<Newton>) -> Self::Output {
        Quantity::new(self.value * rhs.value)
    }
}

impl Div<Quantity<SquareMillimeter>> for Quantity<Newton> {
    type Output = Quantity<MegaPascal>;
    fn div(self, rhs: Quantity<SquareMillimeter>) -> Self::Output {
        assert!(rhs.value != 0.0, "Division by zero in stress calculation");
        // 1 N / mm² = 1 MPa
        Quantity::new(self.value / rhs.value)
    }
}

impl Div<Quantity<SquareMeter>> for Quantity<Newton> {
    type Output = Quantity<Pascal>;
    fn div(self, rhs: Quantity<SquareMeter>) -> Self::Output {
        assert!(rhs.value != 0.0, "Division by zero in stress calculation");
        Quantity::new(self.value / rhs.value)
    }
}

impl Div<Quantity<SquareMeter>> for Quantity<Kilonewton> {
    type Output = Quantity<KiloPascal>;
    fn div(self, rhs: Quantity<SquareMeter>) -> Self::Output {
        assert!(rhs.value != 0.0, "Division by zero in stress calculation");
        Quantity::new(self.value / rhs.value)
    }
}

fn checked_product(left: f64, right: f64) -> Result<f64, UnitError> {
    if !left.is_finite() {
        return Err(UnitError::NonFiniteValue(left));
    }
    if !right.is_finite() {
        return Err(UnitError::NonFiniteValue(right));
    }
    let result = left * right;
    if !result.is_finite() {
        return Err(UnitError::ArithmeticOverflow);
    }
    if left != 0.0 && right != 0.0 && result == 0.0 {
        return Err(UnitError::ArithmeticUnderflow);
    }
    Ok(result)
}

fn checked_quotient(left: f64, right: f64) -> Result<f64, UnitError> {
    if !left.is_finite() {
        return Err(UnitError::NonFiniteValue(left));
    }
    if !right.is_finite() {
        return Err(UnitError::NonFiniteValue(right));
    }
    if right == 0.0 {
        return Err(UnitError::DivisionByZero);
    }
    let result = left / right;
    if !result.is_finite() {
        return Err(UnitError::ArithmeticOverflow);
    }
    if left != 0.0 && result == 0.0 {
        return Err(UnitError::ArithmeticUnderflow);
    }
    Ok(result)
}

impl Quantity<Meter> {
    pub fn try_mul_length(self, rhs: Quantity<Meter>) -> Result<Quantity<SquareMeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }

    pub fn try_mul_area(
        self,
        rhs: Quantity<SquareMeter>,
    ) -> Result<Quantity<CubicMeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }

    pub fn try_mul_force(self, rhs: Quantity<Newton>) -> Result<Quantity<NewtonMeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }

    pub fn try_mul_kilonewton(
        self,
        rhs: Quantity<Kilonewton>,
    ) -> Result<Quantity<KilonewtonMeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }
}

impl Quantity<SquareMeter> {
    pub fn try_mul_length(self, rhs: Quantity<Meter>) -> Result<Quantity<CubicMeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }
}

impl Quantity<Millimeter> {
    pub fn try_mul_length(
        self,
        rhs: Quantity<Millimeter>,
    ) -> Result<Quantity<SquareMillimeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }

    pub fn try_mul_force(
        self,
        rhs: Quantity<Newton>,
    ) -> Result<Quantity<NewtonMillimeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }
}

impl Quantity<SquareMillimeter> {
    pub fn try_mul_length(
        self,
        rhs: Quantity<Millimeter>,
    ) -> Result<Quantity<CubicMillimeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }
}

impl Quantity<Newton> {
    pub fn try_mul_length(self, rhs: Quantity<Meter>) -> Result<Quantity<NewtonMeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }

    pub fn try_mul_length_mm(
        self,
        rhs: Quantity<Millimeter>,
    ) -> Result<Quantity<NewtonMillimeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }

    pub fn try_div_area_mm(
        self,
        rhs: Quantity<SquareMillimeter>,
    ) -> Result<Quantity<MegaPascal>, UnitError> {
        checked_quotient(self.value, rhs.value).map(Quantity::new)
    }

    pub fn try_div_area_m(self, rhs: Quantity<SquareMeter>) -> Result<Quantity<Pascal>, UnitError> {
        checked_quotient(self.value, rhs.value).map(Quantity::new)
    }
}

impl Quantity<Kilonewton> {
    pub fn try_mul_length(
        self,
        rhs: Quantity<Meter>,
    ) -> Result<Quantity<KilonewtonMeter>, UnitError> {
        checked_product(self.value, rhs.value).map(Quantity::new)
    }

    pub fn try_div_area_m(
        self,
        rhs: Quantity<SquareMeter>,
    ) -> Result<Quantity<KiloPascal>, UnitError> {
        checked_quotient(self.value, rhs.value).map(Quantity::new)
    }
}

// Serde implementation ensuring unit label is always preserved
impl<U: Unit> Serialize for Quantity<U> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("Quantity", 2)?;
        state.serialize_field("value", &self.value)?;
        state.serialize_field("unit", U::symbol())?;
        state.end()
    }
}

impl<'de, U: Unit> Deserialize<'de> for Quantity<U> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct RawQuantity {
            value: f64,
            unit: String,
        }

        let raw = RawQuantity::deserialize(deserializer)?;
        if raw.unit != U::symbol() {
            return Err(serde::de::Error::custom(format!(
                "Expected unit symbol '{}', found '{}'",
                U::symbol(),
                raw.unit
            )));
        }
        Quantity::try_new(raw.value).map_err(serde::de::Error::custom)
    }
}

#[derive(schemars::JsonSchema)]
#[allow(dead_code)]
struct QuantitySchema {
    value: f64,
    unit: String,
}

impl<U: Unit> schemars::JsonSchema for Quantity<U> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Owned(format!(
            "Quantity_{}",
            U::symbol()
                .replace('²', "2")
                .replace('³', "3")
                .replace('⁴', "4")
                .replace('·', "_")
                .replace('/', "_per_")
        ))
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        QuantitySchema::json_schema(generator)
    }
}

// -----------------------------------------------------------------------------
// Convenient Type Aliases
// -----------------------------------------------------------------------------

pub type LengthMeter = Quantity<Meter>;
pub type LengthCm = Quantity<Centimeter>;
pub type LengthMm = Quantity<Millimeter>;
pub type LengthInch = Quantity<Inch>;
pub type LengthFoot = Quantity<Foot>;
pub type ForceKn = Quantity<Kilonewton>;
pub type ForceN = Quantity<Newton>;
pub type ForcePerLengthNM = Quantity<NewtonPerMeter>;
pub type ForcePerLengthKNM = Quantity<KilonewtonPerMeter>;
pub type MomentKnM = Quantity<KilonewtonMeter>;
pub type MomentNm = Quantity<NewtonMeter>;
pub type MomentNmm = Quantity<NewtonMillimeter>;
pub type StressMpa = Quantity<MegaPascal>;
pub type StressKpa = Quantity<KiloPascal>;
pub type StressPa = Quantity<Pascal>;
pub type AreaM2 = Quantity<SquareMeter>;
pub type AreaMm2 = Quantity<SquareMillimeter>;
pub type VolumeM3 = Quantity<CubicMeter>;
pub type VolumeMm3 = Quantity<CubicMillimeter>;
pub type MassG = Quantity<Gram>;
pub type MassKg = Quantity<Kilogram>;
pub type MassTonne = Quantity<Tonne>;
pub type SecondMomentOfAreaM4 = Quantity<Meter4>;
pub type SecondMomentOfAreaMm4 = Quantity<Millimeter4>;
pub type SecondMomentOfAreaCm4 = Quantity<Centimeter4>;
pub type SpecificWeightNM3 = Quantity<NewtonPerCubicMeter>;
pub type SpecificWeightKNM3 = Quantity<KilonewtonPerCubicMeter>;
pub type DensityKgM3 = Quantity<KilogramPerCubicMeter>;
pub type DensityGCm3 = Quantity<GramPerCubicCentimeter>;
pub type AngleRad = Quantity<Radian>;
pub type AngleMrad = Quantity<Milliradian>;
pub type AngleDeg = Quantity<Degree>;
pub type AccelerationMps2 = Quantity<MeterPerSecondSquared>;
pub type AccelerationG = Quantity<StandardGravityG>;
pub type AccelerationGal = Quantity<Gal>;
pub type RotationalStiffnessNmRad = Quantity<NewtonMeterPerRadian>;
pub type RotationalStiffnessKNmRad = Quantity<KilonewtonMeterPerRadian>;
pub type TimeS = Quantity<Second>;
pub type TimeMs = Quantity<Millisecond>;
pub type FrequencyHz = Quantity<Hertz>;
pub type AngularFrequencyRadS = Quantity<RadiansPerSecond>;
pub type VelocityMps = Quantity<MeterPerSecond>;
pub type VelocityMmps = Quantity<MillimeterPerSecond>;

/// Standard acceleration due to gravity g0 in m/s² (ISO 80000-3).
pub const STANDARD_GRAVITY_M_S2: f64 = 9.80665;

impl Quantity<KilogramPerCubicMeter> {
    /// Converts mass density (kg/m³) to specific weight (N/m³) under standard gravity (9.80665 m/s²).
    pub fn to_specific_weight(&self) -> Result<Quantity<NewtonPerCubicMeter>, UnitError> {
        Quantity::<NewtonPerCubicMeter>::try_new(self.value * STANDARD_GRAVITY_M_S2)
    }
}

impl Quantity<NewtonPerCubicMeter> {
    /// Converts specific weight (N/m³) to mass density (kg/m³) under standard gravity (9.80665 m/s²).
    pub fn to_density(&self) -> Result<Quantity<KilogramPerCubicMeter>, UnitError> {
        Quantity::<KilogramPerCubicMeter>::try_new(self.value / STANDARD_GRAVITY_M_S2)
    }
}

// Helper Constructors
pub struct Length;
impl Length {
    pub const fn meters(v: f64) -> LengthMeter {
        LengthMeter::new(v)
    }
    pub const fn centimeters(v: f64) -> LengthCm {
        LengthCm::new(v)
    }
    pub const fn millimeters(v: f64) -> LengthMm {
        LengthMm::new(v)
    }
    pub const fn inches(v: f64) -> LengthInch {
        LengthInch::new(v)
    }
    pub const fn feet(v: f64) -> LengthFoot {
        LengthFoot::new(v)
    }
}

pub struct Force;
impl Force {
    pub const fn kilonewtons(v: f64) -> ForceKn {
        ForceKn::new(v)
    }
    pub const fn newtons(v: f64) -> ForceN {
        ForceN::new(v)
    }
}

pub struct ForcePerLength;
impl ForcePerLength {
    pub const fn newtons_per_meter(v: f64) -> ForcePerLengthNM {
        ForcePerLengthNM::new(v)
    }
    pub const fn kilonewtons_per_meter(v: f64) -> ForcePerLengthKNM {
        ForcePerLengthKNM::new(v)
    }
}

pub struct Moment;
impl Moment {
    pub const fn kilonewton_meters(v: f64) -> MomentKnM {
        MomentKnM::new(v)
    }
    pub const fn newton_meters(v: f64) -> MomentNm {
        MomentNm::new(v)
    }
    pub const fn newton_millimeters(v: f64) -> MomentNmm {
        MomentNmm::new(v)
    }
}

pub struct Stress;
impl Stress {
    pub const fn megapascals(v: f64) -> StressMpa {
        StressMpa::new(v)
    }
    pub const fn kilopascals(v: f64) -> StressKpa {
        StressKpa::new(v)
    }
    pub const fn pascals(v: f64) -> StressPa {
        StressPa::new(v)
    }
}

pub struct Area;
impl Area {
    pub const fn square_meters(v: f64) -> AreaM2 {
        AreaM2::new(v)
    }
    pub const fn square_millimeters(v: f64) -> AreaMm2 {
        AreaMm2::new(v)
    }
}

pub struct Volume;
impl Volume {
    pub const fn cubic_meters(v: f64) -> VolumeM3 {
        VolumeM3::new(v)
    }
    pub const fn cubic_millimeters(v: f64) -> VolumeMm3 {
        VolumeMm3::new(v)
    }
}

pub struct Mass;
impl Mass {
    pub const fn grams(v: f64) -> MassG {
        MassG::new(v)
    }
    pub const fn kilograms(v: f64) -> MassKg {
        MassKg::new(v)
    }
    pub const fn tonnes(v: f64) -> MassTonne {
        MassTonne::new(v)
    }
}

pub struct SecondMomentOfArea;
impl SecondMomentOfArea {
    pub const fn meters4(v: f64) -> SecondMomentOfAreaM4 {
        SecondMomentOfAreaM4::new(v)
    }
    pub const fn millimeters4(v: f64) -> SecondMomentOfAreaMm4 {
        SecondMomentOfAreaMm4::new(v)
    }
    pub const fn centimeters4(v: f64) -> SecondMomentOfAreaCm4 {
        SecondMomentOfAreaCm4::new(v)
    }
}

pub struct SpecificWeight;
impl SpecificWeight {
    pub const fn newton_per_cubic_meter(v: f64) -> SpecificWeightNM3 {
        SpecificWeightNM3::new(v)
    }
    pub const fn kilonewton_per_cubic_meter(v: f64) -> SpecificWeightKNM3 {
        SpecificWeightKNM3::new(v)
    }
}

pub struct Density;
impl Density {
    pub const fn kilogram_per_cubic_meter(v: f64) -> DensityKgM3 {
        DensityKgM3::new(v)
    }
    pub const fn gram_per_cubic_centimeter(v: f64) -> DensityGCm3 {
        DensityGCm3::new(v)
    }
}

pub struct Angle;
impl Angle {
    pub const fn radians(v: f64) -> AngleRad {
        AngleRad::new(v)
    }
    pub const fn milliradians(v: f64) -> AngleMrad {
        AngleMrad::new(v)
    }
    pub const fn degrees(v: f64) -> AngleDeg {
        AngleDeg::new(v)
    }
}

pub struct Acceleration;
impl Acceleration {
    pub const fn meters_per_second_squared(v: f64) -> AccelerationMps2 {
        AccelerationMps2::new(v)
    }
    pub const fn standard_gravity_g(v: f64) -> AccelerationG {
        AccelerationG::new(v)
    }
    pub const fn gal(v: f64) -> AccelerationGal {
        AccelerationGal::new(v)
    }
}

pub struct RotationalStiffness;
impl RotationalStiffness {
    pub const fn newton_meters_per_radian(v: f64) -> RotationalStiffnessNmRad {
        RotationalStiffnessNmRad::new(v)
    }
    pub const fn kilonewton_meters_per_radian(v: f64) -> RotationalStiffnessKNmRad {
        RotationalStiffnessKNmRad::new(v)
    }
}

pub struct Time;
impl Time {
    pub const fn seconds(v: f64) -> TimeS {
        TimeS::new(v)
    }
    pub const fn milliseconds(v: f64) -> TimeMs {
        TimeMs::new(v)
    }
}

pub struct Frequency;
impl Frequency {
    pub const fn hertz(v: f64) -> FrequencyHz {
        FrequencyHz::new(v)
    }
    pub const fn radians_per_second(v: f64) -> AngularFrequencyRadS {
        AngularFrequencyRadS::new(v)
    }
}

pub struct Velocity;
impl Velocity {
    pub const fn meters_per_second(v: f64) -> VelocityMps {
        VelocityMps::new(v)
    }
    pub const fn millimeters_per_second(v: f64) -> VelocityMmps {
        VelocityMmps::new(v)
    }
}
