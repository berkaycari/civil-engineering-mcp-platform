use crate::entity::GeometryPrimitive;
use crate::error::GeometryError;
use crate::intersection::{arc_arc, line_arc, line_line, IntersectionResult};
use crate::polyline::Polyline2;
use crate::polyline::PolylineSegment2;
use crate::tolerance::GeometricTolerance;
use cemp_units::{AreaM2, LengthMeter};

pub fn length(primitive: &GeometryPrimitive) -> Option<LengthMeter> {
    primitive.length()
}

pub fn area(primitive: &GeometryPrimitive) -> Result<AreaM2, GeometryError> {
    match primitive {
        GeometryPrimitive::Circle(circle) => Ok(circle.area()),
        GeometryPrimitive::Polyline(polyline) => closed_polyline_area(polyline),
        _ => Err(GeometryError::InvalidMeasurement(
            "area is defined only for circles and valid closed polylines".into(),
        )),
    }
}

pub fn closed_polyline_area(polyline: &Polyline2) -> Result<AreaM2, GeometryError> {
    closed_polyline_area_with_tolerance(polyline, &GeometricTolerance::default())
}

pub fn closed_polyline_area_with_tolerance(
    polyline: &Polyline2,
    tolerance: &GeometricTolerance,
) -> Result<AreaM2, GeometryError> {
    if !polyline.is_closed() {
        return Err(GeometryError::InvalidMeasurement(
            "open polyline has no enclosed area".into(),
        ));
    }
    let segments: Vec<_> = polyline.segments().collect();
    for first in 0..segments.len() {
        for second in (first + 1)..segments.len() {
            let result = match (&segments[first], &segments[second]) {
                (
                    PolylineSegment2::Line { start: a, end: b },
                    PolylineSegment2::Line { start: c, end: d },
                ) => line_line(
                    &crate::line::LineSegment2 { start: *a, end: *b },
                    &crate::line::LineSegment2 { start: *c, end: *d },
                    tolerance,
                ),
                (PolylineSegment2::Line { start: a, end: b }, PolylineSegment2::Arc(arc))
                | (PolylineSegment2::Arc(arc), PolylineSegment2::Line { start: a, end: b }) => {
                    line_arc(
                        &crate::line::LineSegment2 { start: *a, end: *b },
                        arc,
                        tolerance,
                    )
                }
                (PolylineSegment2::Arc(first), PolylineSegment2::Arc(second)) => {
                    arc_arc(first, second, tolerance)
                }
            };
            let adjacent = first + 1 == second || (first == 0 && second + 1 == segments.len());
            let expected = if first + 1 == second {
                segment_end(&segments[first])
            } else if first == 0 && second + 1 == segments.len() {
                segment_start(&segments[first])
            } else {
                None
            };
            let valid_adjacent_contact = adjacent
                && matches!(
                    result,
                    IntersectionResult::Point(_) | IntersectionResult::Tangent(_)
                )
                && expected.is_some_and(|point| {
                    let actual = match result {
                        IntersectionResult::Point(point) | IntersectionResult::Tangent(point) => {
                            point
                        }
                        _ => unreachable!(),
                    };
                    actual.approx_eq(&point, tolerance)
                });
            if !matches!(result, IntersectionResult::None) && !valid_adjacent_contact {
                return Err(GeometryError::InvalidMeasurement(
                    "self-intersecting or overlapping closed polyline".into(),
                ));
            }
        }
    }
    let mut signed_area = 0.0;
    for segment in polyline.segments() {
        match segment {
            crate::polyline::PolylineSegment2::Line { start, end } => {
                signed_area +=
                    (start.x.value() * end.y.value() - end.x.value() * start.y.value()) / 2.0;
            }
            crate::polyline::PolylineSegment2::Arc(arc) => {
                let start = arc.start_point();
                let end = arc.end_point();
                signed_area +=
                    (start.x.value() * end.y.value() - end.x.value() * start.y.value()) / 2.0;
                signed_area += arc.radius.value().powi(2)
                    * (arc.signed_sweep_rad - arc.signed_sweep_rad.sin())
                    / 2.0;
            }
        }
    }
    if !signed_area.is_finite() {
        return Err(GeometryError::InvalidMeasurement(
            "computed area is not finite".into(),
        ));
    }
    Ok(AreaM2::new(signed_area.abs()))
}

fn segment_start(segment: &PolylineSegment2) -> Option<crate::point::Point2> {
    Some(match segment {
        PolylineSegment2::Line { start, .. } => *start,
        PolylineSegment2::Arc(arc) => arc.start_point(),
    })
}

fn segment_end(segment: &PolylineSegment2) -> Option<crate::point::Point2> {
    Some(match segment {
        PolylineSegment2::Line { end, .. } => *end,
        PolylineSegment2::Arc(arc) => arc.end_point(),
    })
}
