use crate::bbox::BoundingBox2;
use crate::error::GeometryError;
use crate::point::Point2;
use crate::tolerance::GeometricTolerance;
use cemp_units::{AreaM2, LengthMeter};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// A 2D circle defined by center point and positive radius.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Circle2 {
    pub center: Point2,
    pub radius: LengthMeter,
}

impl Circle2 {
    /// Creates a new `Circle2` validating that radius is strictly positive and non-degenerate.
    pub fn new(center: Point2, radius: LengthMeter) -> Result<Self, GeometryError> {
        Self::new_with_tolerance(center, radius, &GeometricTolerance::default())
    }

    /// Creates a new `Circle2` with custom tolerance.
    pub fn new_with_tolerance(
        center: Point2,
        radius: LengthMeter,
        tol: &GeometricTolerance,
    ) -> Result<Self, GeometryError> {
        let r_val = radius.value();
        if !r_val.is_finite() {
            return Err(GeometryError::InvalidRadius {
                radius: r_val,
                reason: "Radius must be a finite number".into(),
            });
        }
        if r_val <= 0.0 {
            return Err(GeometryError::InvalidRadius {
                radius: r_val,
                reason: "Radius must be strictly positive".into(),
            });
        }
        if r_val <= tol.linear.value() {
            return Err(GeometryError::InvalidRadius {
                radius: r_val,
                reason: format!(
                    "Radius {:.8} m is less than or equal to minimum linear tolerance {:.8} m",
                    r_val,
                    tol.linear.value()
                ),
            });
        }
        Ok(Self { center, radius })
    }

    /// Returns the diameter of the circle.
    pub fn diameter(&self) -> LengthMeter {
        self.radius * 2.0
    }

    /// Returns the circumference of the circle.
    pub fn circumference(&self) -> LengthMeter {
        self.radius * (2.0 * PI)
    }

    /// Computes the area of the circle.
    pub fn area(&self) -> AreaM2 {
        AreaM2::new(PI * self.radius.value().powi(2))
    }

    /// Computes the axis-aligned bounding box enclosing the circle.
    pub fn bounding_box(&self) -> BoundingBox2 {
        let r = self.radius.value();
        let cx = self.center.x.value();
        let cy = self.center.y.value();

        let min = Point2::from_xy_meters(cx - r, cy - r).expect("Valid finite points");
        let max = Point2::from_xy_meters(cx + r, cy + r).expect("Valid finite points");
        BoundingBox2::new(min, max).expect("Valid bounding box")
    }

    /// Checks if two circles are approximately equal within tolerance.
    pub fn approx_eq(&self, other: &Circle2, tol: &GeometricTolerance) -> bool {
        self.center.approx_eq(&other.center, tol)
            && (self.radius.value() - other.radius.value()).abs() <= tol.linear.value()
    }
}
