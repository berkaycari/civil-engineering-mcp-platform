use crate::bbox::BoundingBox2;
use crate::error::GeometryError;
use crate::point::Point2;
use crate::tolerance::GeometricTolerance;
use crate::vector::Vector2;
use cemp_units::LengthMeter;
use serde::{Deserialize, Serialize};

/// A directed 2D line segment between two distinct endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LineSegment2 {
    pub start: Point2,
    pub end: Point2,
}

impl LineSegment2 {
    /// Creates a new `LineSegment2` validating non-degeneracy using default tolerance.
    pub fn new(start: Point2, end: Point2) -> Result<Self, GeometryError> {
        Self::new_with_tolerance(start, end, &GeometricTolerance::default())
    }

    /// Creates a new `LineSegment2` validating non-degeneracy against a custom tolerance.
    pub fn new_with_tolerance(
        start: Point2,
        end: Point2,
        tol: &GeometricTolerance,
    ) -> Result<Self, GeometryError> {
        let length = start.distance_to(&end);
        if length.value() <= tol.linear.value() {
            return Err(GeometryError::DegenerateLineSegment {
                length: length.value(),
                min_length: tol.linear.value(),
            });
        }
        Ok(Self { start, end })
    }

    /// Returns the length of the line segment in canonical meters.
    pub fn length(&self) -> LengthMeter {
        self.start.distance_to(&self.end)
    }

    /// Returns the displacement vector from `start` to `end`.
    pub fn direction_vector(&self) -> Vector2 {
        self.end - self.start
    }

    /// Returns the normalized dimensionless unit direction `(dx, dy)`.
    pub fn unit_direction(&self) -> (f64, f64) {
        self.direction_vector()
            .normalize()
            .expect("Line segment is verified non-degenerate")
    }

    /// Evaluates the point along the line segment at parameter $t \in [0.0, 1.0]$.
    pub fn point_at_parameter(&self, t: f64) -> Result<Point2, GeometryError> {
        if !t.is_finite() {
            return Err(GeometryError::NonFiniteValue(t));
        }
        let vec = self.direction_vector() * t;
        Ok(self.start + vec)
    }

    /// Computes the bounding box of the line segment.
    pub fn bounding_box(&self) -> BoundingBox2 {
        BoundingBox2::from_points([self.start, self.end])
            .expect("Two points always produce a valid bounding box")
    }

    /// Checks if two line segments are approximately equal (in the same orientation).
    pub fn approx_eq(&self, other: &LineSegment2, tol: &GeometricTolerance) -> bool {
        self.start.approx_eq(&other.start, tol) && self.end.approx_eq(&other.end, tol)
    }
}
