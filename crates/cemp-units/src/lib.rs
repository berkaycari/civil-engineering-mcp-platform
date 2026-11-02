//! # CEMP Units
//!
//! Strongly typed, deterministic engineering quantities and units for civil and
//! structural engineering automation. Prevents raw dimensionless numbers across
//! adapter and domain boundaries.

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

/// Marker trait for an engineering unit.
pub trait Unit: Copy + Clone + PartialEq + fmt::Debug + 'static {
    fn symbol() -> &'static str;
    fn dimension() -> Dimension;
    /// Multiplier to convert to base SI unit (m, N, Pa, etc.)
    fn to_base_factor() -> f64;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dimension {
    Length,
    Area,
    Volume,
    Force,
    Moment,
    Stress,
}

// -----------------------------------------------------------------------------
// Length Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Meter;
impl Unit for Meter {
    fn symbol() -> &'static str {
        "m"
    }
    fn dimension() -> Dimension {
        Dimension::Length
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Millimeter;
impl Unit for Millimeter {
    fn symbol() -> &'static str {
        "mm"
    }
    fn dimension() -> Dimension {
        Dimension::Length
    }
    fn to_base_factor() -> f64 {
        0.001
    }
}

// -----------------------------------------------------------------------------
// Area Units
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SquareMeter;
impl Unit for SquareMeter {
    fn symbol() -> &'static str {
        "m²"
    }
    fn dimension() -> Dimension {
        Dimension::Area
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SquareMillimeter;
impl Unit for SquareMillimeter {
    fn symbol() -> &'static str {
        "mm²"
    }
    fn dimension() -> Dimension {
        Dimension::Area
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
    fn symbol() -> &'static str {
        "m³"
    }
    fn dimension() -> Dimension {
        Dimension::Volume
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CubicMillimeter;
impl Unit for CubicMillimeter {
    fn symbol() -> &'static str {
        "mm³"
    }
    fn dimension() -> Dimension {
        Dimension::Volume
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
    fn symbol() -> &'static str {
        "N"
    }
    fn dimension() -> Dimension {
        Dimension::Force
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Kilonewton;
impl Unit for Kilonewton {
    fn symbol() -> &'static str {
        "kN"
    }
    fn dimension() -> Dimension {
        Dimension::Force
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
    fn symbol() -> &'static str {
        "N·m"
    }
    fn dimension() -> Dimension {
        Dimension::Moment
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KilonewtonMeter;
impl Unit for KilonewtonMeter {
    fn symbol() -> &'static str {
        "kN·m"
    }
    fn dimension() -> Dimension {
        Dimension::Moment
    }
    fn to_base_factor() -> f64 {
        1000.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NewtonMillimeter;
impl Unit for NewtonMillimeter {
    fn symbol() -> &'static str {
        "N·mm"
    }
    fn dimension() -> Dimension {
        Dimension::Moment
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
    fn symbol() -> &'static str {
        "Pa"
    }
    fn dimension() -> Dimension {
        Dimension::Stress
    }
    fn to_base_factor() -> f64 {
        1.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KiloPascal;
impl Unit for KiloPascal {
    fn symbol() -> &'static str {
        "kPa"
    }
    fn dimension() -> Dimension {
        Dimension::Stress
    }
    fn to_base_factor() -> f64 {
        1000.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MegaPascal;
impl Unit for MegaPascal {
    fn symbol() -> &'static str {
        "MPa"
    }
    fn dimension() -> Dimension {
        Dimension::Stress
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

    /// Converts to another unit of the same physical dimension.
    pub fn to<Target: Unit>(&self) -> Quantity<Target> {
        debug_assert_eq!(
            U::dimension(),
            Target::dimension(),
            "Cannot convert between different physical dimensions"
        );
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

impl Mul<Quantity<Millimeter>> for Quantity<SquareMillimeter> {
    type Output = Quantity<CubicMillimeter>;
    fn mul(self, rhs: Quantity<Millimeter>) -> Self::Output {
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
pub type LengthMm = Quantity<Millimeter>;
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
    pub const fn millimeters(v: f64) -> LengthMm {
        LengthMm::new(v)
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
