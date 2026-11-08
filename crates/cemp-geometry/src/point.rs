use crate::error::GeometryError;
use crate::tolerance::GeometricTolerance;
use crate::vector::Vector2;
use cemp_units::{LengthDimension, LengthMeter, Quantity, Unit};
use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};

/// A 2D point in the Cartesian plane with dimension-safe physical coordinates.
///
/// Internal coordinates are normalized to canonical meters (`LengthMeter`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2 {
    pub x: LengthMeter,
    pub y: LengthMeter,
}

impl Point2 {
    /// Creates a new `Point2` from dimension-safe length quantities in meters.
    ///
    /// Validates that both coordinates are finite numbers (not NaN or Inf).
    pub fn new(x: LengthMeter, y: LengthMeter) -> Result<Self, GeometryError> {
        if !x.value().is_finite() || !y.value().is_finite() {
            return Err(GeometryError::NonFiniteCoordinate {
                x: x.value(),
                y: y.value(),
            });
        }
        Ok(Self { x, y })
    }

    /// Convenience constructor from raw meter values.
    pub fn from_xy_meters(x: f64, y: f64) -> Result<Self, GeometryError> {
        Self::new(LengthMeter::new(x), LengthMeter::new(y))
    }

    /// Creates a `Point2` from any strongly typed length quantities (e.g. millimeters, feet, inches).
    pub fn from_quantities<
        U1: Unit<Dimension = LengthDimension>,
        U2: Unit<Dimension = LengthDimension>,
    >(
        x: Quantity<U1>,
        y: Quantity<U2>,
    ) -> Result<Self, GeometryError> {
        Self::new(x.to(), y.to())
    }

    /// Origin point (0.0 m, 0.0 m).
    pub fn origin() -> Self {
        Self {
            x: LengthMeter::new(0.0),
            y: LengthMeter::new(0.0),
        }
    }

    /// Returns the X coordinate converted to the specified length unit.
    pub fn x_as<Target: Unit<Dimension = LengthDimension>>(&self) -> Quantity<Target> {
        self.x.to()
    }

    /// Returns the Y coordinate converted to the specified length unit.
    pub fn y_as<Target: Unit<Dimension = LengthDimension>>(&self) -> Quantity<Target> {
        self.y.to()
    }

    /// Computes the Euclidean distance to another point.
    pub fn distance_to(&self, other: &Point2) -> LengthMeter {
        let dx = self.x.value() - other.x.value();
        let dy = self.y.value() - other.y.value();
        LengthMeter::new(dx.hypot(dy))
    }

    /// Checks if two points are coincident within the given geometric tolerance.
    pub fn approx_eq(&self, other: &Point2, tol: &GeometricTolerance) -> bool {
        self.distance_to(other).value() <= tol.linear.value()
    }
}

// Point2 - Point2 = Vector2
impl Sub for Point2 {
    type Output = Vector2;
    fn sub(self, rhs: Point2) -> Self::Output {
        Vector2 {
            dx: self.x - rhs.x,
            dy: self.y - rhs.y,
        }
    }
}

// Point2 + Vector2 = Point2
impl Add<Vector2> for Point2 {
    type Output = Point2;
    fn add(self, rhs: Vector2) -> Self::Output {
        Point2 {
            x: self.x + rhs.dx,
            y: self.y + rhs.dy,
        }
    }
}

// Point2 - Vector2 = Point2
impl Sub<Vector2> for Point2 {
    type Output = Point2;
    fn sub(self, rhs: Vector2) -> Self::Output {
        Point2 {
            x: self.x - rhs.dx,
            y: self.y - rhs.dy,
        }
    }
}
