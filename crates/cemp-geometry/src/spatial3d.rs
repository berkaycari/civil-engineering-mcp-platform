use crate::bbox::BoundingBox2;
use crate::error::GeometryError;
use crate::point::Point2;
use crate::tolerance::GeometricTolerance;
use cemp_units::LengthMeter;
use serde::{Deserialize, Serialize};

/// A 3D point in Cartesian space with dimension-safe canonical meter coordinates (`Z` preserved).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point3 {
    pub x: LengthMeter,
    pub y: LengthMeter,
    pub z: LengthMeter,
}

impl Point3 {
    /// Creates a validated 3D point, rejecting non-finite coordinates (`NaN` / `Infinity`).
    pub fn new(x: LengthMeter, y: LengthMeter, z: LengthMeter) -> Result<Self, GeometryError> {
        if !x.value().is_finite() || !y.value().is_finite() {
            return Err(GeometryError::NonFiniteCoordinate {
                x: x.value(),
                y: y.value(),
            });
        }
        if !z.value().is_finite() {
            return Err(GeometryError::NonFiniteValue(z.value()));
        }
        Ok(Self { x, y, z })
    }

    /// Convenience constructor from raw meter values.
    pub fn from_xyz_meters(x: f64, y: f64, z: f64) -> Result<Self, GeometryError> {
        Self::new(
            LengthMeter::new(x),
            LengthMeter::new(y),
            LengthMeter::new(z),
        )
    }

    /// Origin point `(0.0 m, 0.0 m, 0.0 m)`.
    pub fn origin() -> Self {
        Self {
            x: LengthMeter::new(0.0),
            y: LengthMeter::new(0.0),
            z: LengthMeter::new(0.0),
        }
    }

    /// Projects to a 2D point by explicitly discarding `z`.
    /// Callers must only invoke this when planar XY projection is explicitly requested.
    pub fn project_xy(&self) -> Point2 {
        Point2 {
            x: self.x,
            y: self.y,
        }
    }

    /// Computes 3D Euclidean distance to another `Point3`.
    pub fn distance_to(&self, other: &Point3) -> LengthMeter {
        let dx = self.x.value() - other.x.value();
        let dy = self.y.value() - other.y.value();
        let dz = self.z.value() - other.z.value();
        LengthMeter::new((dx * dx + dy * dy + dz * dz).sqrt())
    }

    /// Checks whether two 3D points are coincident within the given linear tolerance.
    pub fn approx_eq(&self, other: &Point3, tol: &GeometricTolerance) -> bool {
        self.distance_to(other).value() <= tol.linear.value()
    }
}

/// A dimensionless or physical 3D direction/normal vector with finite coordinate validation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vector3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vector3 {
    /// Default WCS +Z extrusion normal `(0, 0, 1)`.
    pub fn unit_z() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        }
    }

    /// Creates a validated finite 3D vector.
    pub fn new(x: f64, y: f64, z: f64) -> Result<Self, GeometryError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(GeometryError::NonFiniteCoordinate { x, y });
        }
        if !z.is_finite() {
            return Err(GeometryError::NonFiniteValue(z));
        }
        Ok(Self { x, y, z })
    }

    /// Euclidean norm of the vector.
    pub fn magnitude(&self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }

    /// Returns the normalized unit vector, rejecting near-zero vectors.
    pub fn normalize(&self) -> Result<Self, GeometryError> {
        let mag = self.magnitude();
        if mag <= 1e-12 {
            return Err(GeometryError::ZeroVectorNormalization);
        }
        Ok(Self {
            x: self.x / mag,
            y: self.y / mag,
            z: self.z / mag,
        })
    }

    /// Returns true if this vector aligns with the WCS `+Z` axis `(0, 0, 1)` within tolerance.
    pub fn is_wcs_z_normal(&self, tol: &GeometricTolerance) -> bool {
        (self.x - 0.0).abs() <= tol.relative
            && (self.y - 0.0).abs() <= tol.relative
            && (self.z - 1.0).abs() <= tol.relative
    }
}

/// An axis-aligned 3D bounding box defined by minimum and maximum meter coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox3 {
    pub min: Point3,
    pub max: Point3,
}

impl BoundingBox3 {
    /// Creates a validated `BoundingBox3`, rejecting inverted bounds.
    pub fn new(min: Point3, max: Point3) -> Result<Self, GeometryError> {
        if min.x.value() > max.x.value()
            || min.y.value() > max.y.value()
            || min.z.value() > max.z.value()
        {
            return Err(GeometryError::InvalidBoundingBox {
                min_x: min.x.value(),
                max_x: max.x.value(),
                min_y: min.y.value(),
                max_y: max.y.value(),
            });
        }
        Ok(Self { min, max })
    }

    /// Computes the enclosing 3D bounding box over an iterator of points.
    pub fn from_points<I: IntoIterator<Item = Point3>>(points: I) -> Result<Self, GeometryError> {
        let mut iter = points.into_iter();
        let first = iter.next().ok_or(GeometryError::EmptyBoundingBox)?;
        let mut min_x = first.x.value();
        let mut max_x = first.x.value();
        let mut min_y = first.y.value();
        let mut max_y = first.y.value();
        let mut min_z = first.z.value();
        let mut max_z = first.z.value();

        for p in iter {
            let (px, py, pz) = (p.x.value(), p.y.value(), p.z.value());
            if !px.is_finite() || !py.is_finite() {
                return Err(GeometryError::NonFiniteCoordinate { x: px, y: py });
            }
            if !pz.is_finite() {
                return Err(GeometryError::NonFiniteValue(pz));
            }
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
            min_z = min_z.min(pz);
            max_z = max_z.max(pz);
        }

        Self::new(
            Point3::from_xyz_meters(min_x, min_y, min_z)?,
            Point3::from_xyz_meters(max_x, max_y, max_z)?,
        )
    }

    /// Projects this 3D box onto the XY plane.
    pub fn to_xy_bbox(&self) -> Result<BoundingBox2, GeometryError> {
        BoundingBox2::new(self.min.project_xy(), self.max.project_xy())
    }

    /// Checks whether a 3D point lies inside or on the boundary of the box.
    pub fn contains_point(&self, p: &Point3) -> bool {
        p.x.value() >= self.min.x.value()
            && p.x.value() <= self.max.x.value()
            && p.y.value() >= self.min.y.value()
            && p.y.value() <= self.max.y.value()
            && p.z.value() >= self.min.z.value()
            && p.z.value() <= self.max.z.value()
    }

    /// Checks whether two 3D bounding boxes overlap or touch on all axes.
    pub fn intersects(&self, other: &BoundingBox3) -> bool {
        self.min.x.value() <= other.max.x.value()
            && self.max.x.value() >= other.min.x.value()
            && self.min.y.value() <= other.max.y.value()
            && self.max.y.value() >= other.min.y.value()
            && self.min.z.value() <= other.max.z.value()
            && self.max.z.value() >= other.min.z.value()
    }

    /// Checks whether this 3D box overlaps a 2D XY query rectangle.
    pub fn intersects_xy(
        &self,
        min_x: f64,
        min_y: f64,
        max_x: f64,
        max_y: f64,
        tol: &GeometricTolerance,
    ) -> bool {
        let eps = tol.linear.value();
        self.min.x.value() <= max_x + eps
            && self.max.x.value() >= min_x - eps
            && self.min.y.value() <= max_y + eps
            && self.max.y.value() >= min_y - eps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point3_and_bbox3_preserve_z_and_reject_non_finite() {
        let p1 = Point3::from_xyz_meters(1.0, 2.0, 3.5).unwrap();
        let p2 = Point3::from_xyz_meters(4.0, 6.0, -1.25).unwrap();
        let bbox = BoundingBox3::from_points([p1, p2]).unwrap();
        assert!((bbox.min.z.value() - (-1.25)).abs() < 1e-12);
        assert!((bbox.max.z.value() - 3.5).abs() < 1e-12);
        assert!(Point3::from_xyz_meters(0.0, 0.0, f64::NAN).is_err());
        assert!(Point3::from_xyz_meters(f64::INFINITY, 0.0, 0.0).is_err());
    }

    #[test]
    fn vector3_wcs_normal_and_normalization_work() {
        let tol = GeometricTolerance::default();
        let z = Vector3::unit_z();
        assert!(z.is_wcs_z_normal(&tol));
        let tilted = Vector3::new(0.0, 3.0, 4.0).unwrap();
        assert!(!tilted.is_wcs_z_normal(&tol));
        let unit = tilted.normalize().unwrap();
        assert!((unit.magnitude() - 1.0).abs() < 1e-12);
        assert!(Vector3::new(0.0, 0.0, 0.0).unwrap().normalize().is_err());
    }
}
