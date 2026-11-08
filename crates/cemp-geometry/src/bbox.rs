use crate::error::GeometryError;
use crate::point::Point2;
use crate::tolerance::GeometricTolerance;
use cemp_units::{AreaM2, LengthMeter};
use serde::{Deserialize, Serialize};

/// An axis-aligned 2D bounding box defined by minimum and maximum corner points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox2 {
    pub min: Point2,
    pub max: Point2,
}

impl BoundingBox2 {
    /// Creates a new `BoundingBox2` and validates that `min <= max`.
    pub fn new(min: Point2, max: Point2) -> Result<Self, GeometryError> {
        if min.x.value() > max.x.value() || min.y.value() > max.y.value() {
            return Err(GeometryError::InvalidBoundingBox {
                min_x: min.x.value(),
                max_x: max.x.value(),
                min_y: min.y.value(),
                max_y: max.y.value(),
            });
        }
        Ok(Self { min, max })
    }

    /// Computes the bounding box enclosing an iterator of points.
    pub fn from_points<I: IntoIterator<Item = Point2>>(points: I) -> Result<Self, GeometryError> {
        let mut iter = points.into_iter();
        let first = iter.next().ok_or(GeometryError::EmptyBoundingBox)?;

        let mut min_x = first.x.value();
        let mut max_x = first.x.value();
        let mut min_y = first.y.value();
        let mut max_y = first.y.value();

        for p in iter {
            let px = p.x.value();
            let py = p.y.value();
            if px < min_x {
                min_x = px;
            }
            if px > max_x {
                max_x = px;
            }
            if py < min_y {
                min_y = py;
            }
            if py > max_y {
                max_y = py;
            }
        }

        let min = Point2::from_xy_meters(min_x, min_y)?;
        let max = Point2::from_xy_meters(max_x, max_y)?;
        Self::new(min, max)
    }

    /// Width along the X axis.
    pub fn width(&self) -> LengthMeter {
        self.max.x - self.min.x
    }

    /// Height along the Y axis.
    pub fn height(&self) -> LengthMeter {
        self.max.y - self.min.y
    }

    /// 2D area enclosed by the bounding box.
    pub fn area(&self) -> AreaM2 {
        self.width() * self.height()
    }

    /// Checks if a point is within or on the boundary of the bounding box.
    pub fn contains_point(&self, p: &Point2) -> bool {
        p.x.value() >= self.min.x.value()
            && p.x.value() <= self.max.x.value()
            && p.y.value() >= self.min.y.value()
            && p.y.value() <= self.max.y.value()
    }

    /// Checks if a point is within or on the boundary of the bounding box with tolerance.
    pub fn contains_point_with_tol(&self, p: &Point2, tol: &GeometricTolerance) -> bool {
        let eps = tol.linear.value();
        p.x.value() >= self.min.x.value() - eps
            && p.x.value() <= self.max.x.value() + eps
            && p.y.value() >= self.min.y.value() - eps
            && p.y.value() <= self.max.y.value() + eps
    }

    /// Checks if this bounding box intersects with another.
    pub fn intersects(&self, other: &BoundingBox2) -> bool {
        self.min.x.value() <= other.max.x.value()
            && self.max.x.value() >= other.min.x.value()
            && self.min.y.value() <= other.max.y.value()
            && self.max.y.value() >= other.min.y.value()
    }

    /// Computes the union bounding box that encloses both bounding boxes.
    pub fn union(&self, other: &BoundingBox2) -> BoundingBox2 {
        let min_x = self.min.x.value().min(other.min.x.value());
        let min_y = self.min.y.value().min(other.min.y.value());
        let max_x = self.max.x.value().max(other.max.x.value());
        let max_y = self.max.y.value().max(other.max.y.value());

        BoundingBox2 {
            min: Point2::from_xy_meters(min_x, min_y).expect("Valid finite points"),
            max: Point2::from_xy_meters(max_x, max_y).expect("Valid finite points"),
        }
    }

    /// Expands this bounding box to include the specified point.
    pub fn expand_to_include(&mut self, p: &Point2) {
        let min_x = self.min.x.value().min(p.x.value());
        let min_y = self.min.y.value().min(p.y.value());
        let max_x = self.max.x.value().max(p.x.value());
        let max_y = self.max.y.value().max(p.y.value());

        self.min = Point2::from_xy_meters(min_x, min_y).expect("Valid finite points");
        self.max = Point2::from_xy_meters(max_x, max_y).expect("Valid finite points");
    }
}
