use crate::error::GeometryError;
use crate::tolerance::GeometricTolerance;
use cemp_units::{AreaM2, LengthDimension, LengthMeter, Quantity, Unit};
use serde::{Deserialize, Serialize};
use std::ops::{Add, Div, Mul, Sub};

/// A 2D displacement vector in the Cartesian plane with dimension-safe physical coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vector2 {
    pub dx: LengthMeter,
    pub dy: LengthMeter,
}

impl Vector2 {
    /// Creates a new `Vector2` from dimension-safe length quantities in meters.
    pub fn new(dx: LengthMeter, dy: LengthMeter) -> Result<Self, GeometryError> {
        if !dx.value().is_finite() || !dy.value().is_finite() {
            return Err(GeometryError::NonFiniteCoordinate {
                x: dx.value(),
                y: dy.value(),
            });
        }
        Ok(Self { dx, dy })
    }

    /// Convenience constructor from raw meter values.
    pub fn from_xy_meters(dx: f64, dy: f64) -> Result<Self, GeometryError> {
        Self::new(LengthMeter::new(dx), LengthMeter::new(dy))
    }

    /// Creates a `Vector2` from any strongly typed length quantities.
    pub fn from_quantities<
        U1: Unit<Dimension = LengthDimension>,
        U2: Unit<Dimension = LengthDimension>,
    >(
        dx: Quantity<U1>,
        dy: Quantity<U2>,
    ) -> Result<Self, GeometryError> {
        Self::new(dx.to(), dy.to())
    }

    /// Zero vector (0.0 m, 0.0 m).
    pub fn zero() -> Self {
        Self {
            dx: LengthMeter::new(0.0),
            dy: LengthMeter::new(0.0),
        }
    }

    /// Computes the magnitude (length) of the displacement vector.
    pub fn magnitude(&self) -> LengthMeter {
        LengthMeter::new(self.dx.value().hypot(self.dy.value()))
    }

    /// Computes the square of the magnitude in square meters.
    pub fn magnitude_squared(&self) -> AreaM2 {
        AreaM2::new(self.dx.value().powi(2) + self.dy.value().powi(2))
    }

    /// Computes the scalar dot product with another vector.
    pub fn dot(&self, other: &Vector2) -> AreaM2 {
        AreaM2::new(self.dx.value() * other.dx.value() + self.dy.value() * other.dy.value())
    }

    /// Computes the 2D cross product ($v_1 \times v_2 = dx_1 \cdot dy_2 - dy_1 \cdot dx_2$)
    /// representing the signed Z component of the perpendicular cross product.
    pub fn cross_z(&self, other: &Vector2) -> AreaM2 {
        AreaM2::new(self.dx.value() * other.dy.value() - self.dy.value() * other.dx.value())
    }

    /// Computes the unit direction vector as dimensionless `(f64, f64)`.
    ///
    /// Returns `GeometryError::ZeroVectorNormalization` if magnitude is zero within tolerance.
    pub fn normalize(&self) -> Result<(f64, f64), GeometryError> {
        let mag = self.magnitude().value();
        if mag <= 1e-12 {
            return Err(GeometryError::ZeroVectorNormalization);
        }
        Ok((self.dx.value() / mag, self.dy.value() / mag))
    }

    /// Checks if two vectors are approximately equal within tolerance.
    pub fn approx_eq(&self, other: &Vector2, tol: &GeometricTolerance) -> bool {
        let diff = *self - *other;
        diff.magnitude().value() <= tol.linear.value()
    }
}

impl Add for Vector2 {
    type Output = Vector2;
    fn add(self, rhs: Vector2) -> Self::Output {
        Vector2 {
            dx: self.dx + rhs.dx,
            dy: self.dy + rhs.dy,
        }
    }
}

impl Sub for Vector2 {
    type Output = Vector2;
    fn sub(self, rhs: Vector2) -> Self::Output {
        Vector2 {
            dx: self.dx - rhs.dx,
            dy: self.dy - rhs.dy,
        }
    }
}

impl Mul<f64> for Vector2 {
    type Output = Vector2;
    fn mul(self, rhs: f64) -> Self::Output {
        Vector2 {
            dx: self.dx * rhs,
            dy: self.dy * rhs,
        }
    }
}

impl Mul<Vector2> for f64 {
    type Output = Vector2;
    fn mul(self, rhs: Vector2) -> Self::Output {
        rhs * self
    }
}

impl Div<f64> for Vector2 {
    type Output = Vector2;
    fn div(self, rhs: f64) -> Self::Output {
        assert!(rhs != 0.0, "Vector division by zero");
        Vector2 {
            dx: self.dx.try_div_scalar(rhs).expect("valid non-zero divisor"),
            dy: self.dy.try_div_scalar(rhs).expect("valid non-zero divisor"),
        }
    }
}

impl Vector2 {
    /// Checked fallible scalar division returning `GeometryError` on zero or non-finite inputs.
    pub fn try_div_scalar(self, rhs: f64) -> Result<Self, GeometryError> {
        let map_err = |err| match err {
            cemp_units::UnitError::NonFiniteValue(v) => GeometryError::NonFiniteValue(v),
            _ => GeometryError::ZeroVectorNormalization,
        };
        let dx = self.dx.try_div_scalar(rhs).map_err(map_err)?;
        let dy = self.dy.try_div_scalar(rhs).map_err(map_err)?;
        Ok(Self { dx, dy })
    }
}
