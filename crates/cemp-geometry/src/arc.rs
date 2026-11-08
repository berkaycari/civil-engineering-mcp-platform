use crate::bbox::BoundingBox2;
use crate::error::GeometryError;
use crate::point::Point2;
use crate::tolerance::{normalize_angle, GeometricTolerance};
use cemp_units::LengthMeter;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// A 2D circular arc defined by center, radius, start angle, and end angle.
///
/// ## Orientation and Sweep Semantics:
/// - **Internal Angular Convention:** Radians, normalized to the interval $[0, 2\pi)$.
/// - **Orientation:** Counterclockwise (CCW) from the positive X axis ($[1, 0]$), consistent with AutoCAD DXF.
/// - **Sweep Direction:** Sweeps counterclockwise from `start_angle_rad` to `end_angle_rad`.
///   If `end_angle_rad < start_angle_rad`, the arc crosses the 0-radian boundary ($+X$ axis).
/// - **Non-Degeneracy:** Arcs with effectively zero sweep angle ($\le \text{angular tolerance}$) are rejected.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Arc2 {
    pub center: Point2,
    pub radius: LengthMeter,
    pub start_angle_rad: f64,
    pub end_angle_rad: f64,
}

impl Arc2 {
    /// Creates a new `Arc2` using angles in radians, validated with default tolerance.
    pub fn new(
        center: Point2,
        radius: LengthMeter,
        start_angle_rad: f64,
        end_angle_rad: f64,
    ) -> Result<Self, GeometryError> {
        Self::new_with_tolerance(
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
            &GeometricTolerance::default(),
        )
    }

    /// Creates a new `Arc2` using angles in degrees (as commonly provided by DXF files).
    pub fn from_degrees(
        center: Point2,
        radius: LengthMeter,
        start_angle_deg: f64,
        end_angle_deg: f64,
    ) -> Result<Self, GeometryError> {
        Self::new(
            center,
            radius,
            start_angle_deg.to_radians(),
            end_angle_deg.to_radians(),
        )
    }

    /// Creates a new `Arc2` validating against a custom geometric tolerance.
    pub fn new_with_tolerance(
        center: Point2,
        radius: LengthMeter,
        start_angle_rad: f64,
        end_angle_rad: f64,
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

        if !start_angle_rad.is_finite() {
            return Err(GeometryError::NonFiniteValue(start_angle_rad));
        }
        if !end_angle_rad.is_finite() {
            return Err(GeometryError::NonFiniteValue(end_angle_rad));
        }

        let s = normalize_angle(start_angle_rad);
        let e = normalize_angle(end_angle_rad);

        let sweep = if (s - e).abs() <= tol.angular_rad {
            0.0
        } else if e > s {
            e - s
        } else {
            (2.0 * PI - s) + e
        };

        if sweep <= tol.angular_rad {
            return Err(GeometryError::DegenerateArcSweep {
                start_angle: s,
                end_angle: e,
                sweep_angle: sweep,
            });
        }

        Ok(Self {
            center,
            radius,
            start_angle_rad: s,
            end_angle_rad: e,
        })
    }

    /// Computes the counterclockwise sweep angle in radians $\in (0, 2\pi]$.
    pub fn sweep_angle_rad(&self) -> f64 {
        if self.end_angle_rad > self.start_angle_rad {
            self.end_angle_rad - self.start_angle_rad
        } else {
            (2.0 * PI - self.start_angle_rad) + self.end_angle_rad
        }
    }

    /// Computes the counterclockwise sweep angle in degrees $\in (0^\circ, 360^\circ]$.
    pub fn sweep_angle_deg(&self) -> f64 {
        self.sweep_angle_rad().to_degrees()
    }

    /// Returns the start angle in degrees $[0^\circ, 360^\circ)$.
    pub fn start_angle_deg(&self) -> f64 {
        self.start_angle_rad.to_degrees()
    }

    /// Returns the end angle in degrees $[0^\circ, 360^\circ)$.
    pub fn end_angle_deg(&self) -> f64 {
        self.end_angle_rad.to_degrees()
    }

    /// Arc length in canonical meters along the circular curve.
    pub fn length(&self) -> LengthMeter {
        self.radius * self.sweep_angle_rad()
    }

    /// Evaluates the start endpoint of the arc.
    pub fn start_point(&self) -> Point2 {
        let cx = self.center.x.value();
        let cy = self.center.y.value();
        let r = self.radius.value();
        Point2::from_xy_meters(
            cx + r * self.start_angle_rad.cos(),
            cy + r * self.start_angle_rad.sin(),
        )
        .expect("Valid finite point")
    }

    /// Evaluates the end endpoint of the arc.
    pub fn end_point(&self) -> Point2 {
        let cx = self.center.x.value();
        let cy = self.center.y.value();
        let r = self.radius.value();
        Point2::from_xy_meters(
            cx + r * self.end_angle_rad.cos(),
            cy + r * self.end_angle_rad.sin(),
        )
        .expect("Valid finite point")
    }

    /// Evaluates a point along the arc curve at parameter $t \in [0.0, 1.0]$.
    pub fn point_at_parameter(&self, t: f64) -> Result<Point2, GeometryError> {
        if !t.is_finite() {
            return Err(GeometryError::NonFiniteValue(t));
        }
        let angle = normalize_angle(self.start_angle_rad + self.sweep_angle_rad() * t);
        let cx = self.center.x.value();
        let cy = self.center.y.value();
        let r = self.radius.value();
        Point2::from_xy_meters(cx + r * angle.cos(), cy + r * angle.sin())
    }

    /// Computes the exact axis-aligned bounding box of the circular arc.
    ///
    /// Considers both endpoints and any cardinal extremum ($0, \pi/2, \pi, 3\pi/2$) that
    /// falls within the counterclockwise sweep.
    pub fn bounding_box(&self) -> BoundingBox2 {
        let tol = GeometricTolerance::default();
        let p_start = self.start_point();
        let p_end = self.end_point();

        let mut pts = vec![p_start, p_end];

        let cx = self.center.x.value();
        let cy = self.center.y.value();
        let r = self.radius.value();

        let cardinal_angles = [
            (0.0, cx + r, cy),            // 0 rad (+X)
            (PI / 2.0, cx, cy + r),       // pi/2 rad (+Y)
            (PI, cx - r, cy),             // pi rad (-X)
            (3.0 * PI / 2.0, cx, cy - r), // 3pi/2 rad (-Y)
        ];

        for (angle, x, y) in cardinal_angles {
            if tol.is_angle_in_ccw_sweep(angle, self.start_angle_rad, self.end_angle_rad) {
                pts.push(Point2::from_xy_meters(x, y).expect("Valid finite cardinal point"));
            }
        }

        BoundingBox2::from_points(pts).expect("Endpoints guarantee at least 2 points")
    }

    /// Checks if two arcs are approximately equal within tolerance.
    pub fn approx_eq(&self, other: &Arc2, tol: &GeometricTolerance) -> bool {
        self.center.approx_eq(&other.center, tol)
            && (self.radius.value() - other.radius.value()).abs() <= tol.linear.value()
            && tol.angles_equal(self.start_angle_rad, other.start_angle_rad)
            && tol.angles_equal(self.end_angle_rad, other.end_angle_rad)
    }
}
