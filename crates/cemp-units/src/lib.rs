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

#[derive(Error, Debug, PartialEq)]
pub enum UnitError {
    #[error("Incompatible unit conversion from {from} to {to}")]
    IncompatibleConversion { from: String, to: String },
    #[error("Value must be non-negative for this physical quantity: {0}")]
    NegativeValue(f64),
    #[error("Division by zero in physical quantity calculation")]
    DivisionByZero,
}

/// Runtime representation of physical dimension for serialization and reflection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dimension {
    Length,
    Area,
    Volume,
    Force,
    Moment,
    Stress,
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
        let base_value = self.value * U::to_base_factor();
        let target_value = base_value / Target::to_base_factor();
        Quantity::new(target_value)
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
        Ok(Quantity::new(raw.value))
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
