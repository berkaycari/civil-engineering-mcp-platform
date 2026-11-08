use crate::bbox::BoundingBox2;
use crate::error::GeometryError;
use crate::point::Point2;
use crate::tolerance::GeometricTolerance;
use cemp_units::LengthMeter;
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

/// A polyline vertex. Its bulge describes the segment starting at this vertex.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PolylineVertex2 {
    point: Point2,
    bulge_to_next: f64,
}

impl PolylineVertex2 {
    pub fn new(point: Point2, bulge_to_next: f64) -> Result<Self, GeometryError> {
        if !bulge_to_next.is_finite() {
            return Err(GeometryError::NonFiniteBulge {
                index: 0,
                bulge: bulge_to_next,
            });
        }
        Ok(Self {
            point,
            bulge_to_next,
        })
    }

    pub fn point(&self) -> Point2 {
        self.point
    }

    pub fn bulge_to_next(&self) -> f64 {
        self.bulge_to_next
    }
}

/// A circular segment directed from `start` to `end`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DirectedArc2 {
    pub center: Point2,
    pub radius: LengthMeter,
    pub start_angle_rad: f64,
    pub signed_sweep_rad: f64,
}

impl DirectedArc2 {
    pub fn end_angle_rad(&self) -> f64 {
        self.start_angle_rad + self.signed_sweep_rad
    }

    pub fn start_point(&self) -> Point2 {
        point_on_circle(self.center, self.radius.value(), self.start_angle_rad)
    }

    pub fn end_point(&self) -> Point2 {
        point_on_circle(self.center, self.radius.value(), self.end_angle_rad())
    }

    pub fn length(&self) -> LengthMeter {
        LengthMeter::new(self.radius.value() * self.signed_sweep_rad.abs())
    }

    pub fn bounding_box(&self) -> BoundingBox2 {
        let mut points = vec![self.start_point(), self.end_point()];
        for angle in [0.0, PI / 2.0, PI, 3.0 * PI / 2.0] {
            if angle_in_signed_sweep(angle, self.start_angle_rad, self.signed_sweep_rad) {
                points.push(point_on_circle(self.center, self.radius.value(), angle));
            }
        }
        BoundingBox2::from_points(points).expect("directed arc has endpoints")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum PolylineSegment2 {
    Line { start: Point2, end: Point2 },
    Arc(DirectedArc2),
}

impl PolylineSegment2 {
    pub fn length(&self) -> LengthMeter {
        match self {
            Self::Line { start, end } => start.distance_to(end),
            Self::Arc(arc) => arc.length(),
        }
    }

    pub fn bounding_box(&self) -> BoundingBox2 {
        match self {
            Self::Line { start, end } => {
                BoundingBox2::from_points([*start, *end]).expect("line has endpoints")
            }
            Self::Arc(arc) => arc.bounding_box(),
        }
    }
}

/// Validated 2D DXF-style polyline with explicit open/closed semantics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Polyline2 {
    vertices: Vec<PolylineVertex2>,
    closed: bool,
}

impl Polyline2 {
    pub fn new(vertices: Vec<PolylineVertex2>, closed: bool) -> Result<Self, GeometryError> {
        let required = if closed { 3 } else { 2 };
        if vertices.len() < required {
            return Err(GeometryError::InvalidPolylineVertexCount {
                required,
                actual: vertices.len(),
            });
        }
        let tol = GeometricTolerance::default();
        for (index, vertex) in vertices.iter().enumerate() {
            if !vertex.bulge_to_next.is_finite() {
                return Err(GeometryError::NonFiniteBulge {
                    index,
                    bulge: vertex.bulge_to_next,
                });
            }
            if !closed && index == vertices.len() - 1 && vertex.bulge_to_next != 0.0 {
                return Err(GeometryError::NonZeroTrailingBulge {
                    bulge: vertex.bulge_to_next,
                });
            }
        }
        let segment_count = if closed {
            vertices.len()
        } else {
            vertices.len() - 1
        };
        for index in 0..segment_count {
            let next = (index + 1) % vertices.len();
            if vertices[index]
                .point
                .distance_to(&vertices[next].point)
                .value()
                <= tol.linear.value()
            {
                return Err(GeometryError::DegeneratePolylineSegment {
                    first: index,
                    second: next,
                });
            }
            if vertices[index].bulge_to_next != 0.0 {
                Self::arc_for(&vertices[index], &vertices[next], index, &tol)?;
            }
        }
        Ok(Self { vertices, closed })
    }

    pub fn vertices(&self) -> &[PolylineVertex2] {
        &self.vertices
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn segments(&self) -> impl Iterator<Item = PolylineSegment2> + '_ {
        let count = if self.closed {
            self.vertices.len()
        } else {
            self.vertices.len() - 1
        };
        (0..count).map(|index| {
            let next = (index + 1) % self.vertices.len();
            Self::segment_between(&self.vertices[index], &self.vertices[next], index)
                .expect("validated polyline segment")
        })
    }

    pub fn length(&self) -> LengthMeter {
        LengthMeter::new(
            self.segments()
                .map(|segment| segment.length().value())
                .sum(),
        )
    }

    pub fn bounding_box(&self) -> BoundingBox2 {
        self.segments()
            .map(|segment| segment.bounding_box())
            .reduce(|left, right| left.union(&right))
            .expect("validated polyline has segments")
    }

    fn segment_between(
        start: &PolylineVertex2,
        end: &PolylineVertex2,
        index: usize,
    ) -> Result<PolylineSegment2, GeometryError> {
        if start.bulge_to_next == 0.0 {
            Ok(PolylineSegment2::Line {
                start: start.point,
                end: end.point,
            })
        } else {
            Ok(PolylineSegment2::Arc(Self::arc_for(
                start,
                end,
                index,
                &GeometricTolerance::default(),
            )?))
        }
    }

    fn arc_for(
        start: &PolylineVertex2,
        end: &PolylineVertex2,
        index: usize,
        tol: &GeometricTolerance,
    ) -> Result<DirectedArc2, GeometryError> {
        let bulge = start.bulge_to_next;
        let dx = end.point.x.value() - start.point.x.value();
        let dy = end.point.y.value() - start.point.y.value();
        let chord = dx.hypot(dy);
        let radius = chord * (1.0 + bulge * bulge) / (4.0 * bulge.abs());
        if !radius.is_finite() || radius <= tol.linear.value() {
            return Err(GeometryError::InvalidPolylineArc {
                segment: index,
                reason: "computed radius is not finite or is below tolerance".into(),
            });
        }
        let offset = chord * (1.0 - bulge * bulge) / (4.0 * bulge);
        let midpoint_x = (start.point.x.value() + end.point.x.value()) / 2.0;
        let midpoint_y = (start.point.y.value() + end.point.y.value()) / 2.0;
        let center = Point2::from_xy_meters(
            midpoint_x - dy / chord * offset,
            midpoint_y + dx / chord * offset,
        )?;
        let start_angle = (start.point.y.value() - center.y.value())
            .atan2(start.point.x.value() - center.x.value());
        let sweep = 4.0 * bulge.atan();
        if !sweep.is_finite() || sweep.abs() <= tol.angular_rad {
            return Err(GeometryError::InvalidPolylineArc {
                segment: index,
                reason: "computed sweep is degenerate".into(),
            });
        }
        Ok(DirectedArc2 {
            center,
            radius: LengthMeter::new(radius),
            start_angle_rad: normalize_angle_signed(start_angle),
            signed_sweep_rad: sweep,
        })
    }
}

fn point_on_circle(center: Point2, radius: f64, angle: f64) -> Point2 {
    Point2::from_xy_meters(
        center.x.value() + radius * angle.cos(),
        center.y.value() + radius * angle.sin(),
    )
    .expect("validated finite circle point")
}

fn normalize_angle_signed(angle: f64) -> f64 {
    let mut normalized = angle % TAU;
    if normalized >= PI {
        normalized -= TAU;
    }
    if normalized < -PI {
        normalized += TAU;
    }
    normalized
}

fn angle_in_signed_sweep(angle: f64, start: f64, sweep: f64) -> bool {
    let angle = normalize_angle_signed(angle);
    let delta = if sweep >= 0.0 {
        (angle - start).rem_euclid(TAU)
    } else {
        (start - angle).rem_euclid(TAU)
    };
    delta <= sweep.abs() + 1e-12
}
