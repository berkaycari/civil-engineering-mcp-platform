use crate::entity::{GeometryModel, GeometryPrimitive};
use crate::intersection::{
    arc_arc, circle_arc, circle_circle, line_arc, line_circle, line_line, IntersectionResult,
};
use crate::polyline::PolylineSegment2;
use crate::tolerance::GeometricTolerance;
use cemp_units::LengthMeter;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ValidationDiagnostic {
    pub code: &'static str,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub entity_indices: Vec<usize>,
    pub handles: Vec<Option<String>>,
    pub layers: Vec<String>,
    pub distance: Option<LengthMeter>,
    pub tolerance: LengthMeter,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct ValidationReport {
    pub diagnostics: Vec<ValidationDiagnostic>,
}

impl ValidationReport {
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
    }
}

pub fn validate_model(model: &GeometryModel, tolerance: &GeometricTolerance) -> ValidationReport {
    let mut diagnostics = Vec::new();
    for (index, entity) in model.entities().iter().enumerate() {
        if let GeometryPrimitive::Polyline(polyline) = &entity.primitive {
            let segments: Vec<_> = polyline.segments().collect();
            for first in 0..segments.len() {
                for second in (first + 1)..segments.len() {
                    let result = intersect_segments(&segments[first], &segments[second], tolerance);
                    let adjacent = first + 1 == second
                        || (polyline.is_closed() && first == 0 && second + 1 == segments.len());
                    let expected = if first + 1 == second {
                        segment_end(&segments[first])
                    } else if polyline.is_closed() && first == 0 && second + 1 == segments.len() {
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
                                IntersectionResult::Point(point)
                                | IntersectionResult::Tangent(point) => point,
                                _ => unreachable!(),
                            };
                            actual.approx_eq(&point, tolerance)
                        });
                    if !matches!(result, IntersectionResult::None) && !valid_adjacent_contact {
                        add_diagnostic(
                            &mut diagnostics,
                            "POLYLINE_SELF_INTERSECTION",
                            DiagnosticSeverity::Error,
                            format!("polyline segments {first} and {second} intersect"),
                            &[index],
                            model,
                            tolerance,
                            None,
                        );
                    }
                }
            }
        }
    }
    for first in 0..model.len() {
        for second in (first + 1)..model.len() {
            detect_entity_pair(model, first, second, tolerance, &mut diagnostics);
        }
    }
    diagnostics.sort_by(|a, b| {
        (a.entity_indices.clone(), a.code, a.message.clone()).cmp(&(
            b.entity_indices.clone(),
            b.code,
            b.message.clone(),
        ))
    });
    ValidationReport { diagnostics }
}

pub fn detect_gaps(
    model: &GeometryModel,
    tolerance: &GeometricTolerance,
) -> Vec<ValidationDiagnostic> {
    let endpoints = endpoint_list(model);
    let mut diagnostics = Vec::new();
    for first in 0..endpoints.len() {
        for second in (first + 1)..endpoints.len() {
            if endpoints[first].entity == endpoints[second].entity {
                continue;
            }
            let distance = endpoints[first].point.distance_to(&endpoints[second].point);
            let exact_epsilon = tolerance.linear.value() * 0.1;
            if distance.value() > exact_epsilon
                && distance.value() <= tolerance.comparison_epsilon(distance.value())
            {
                diagnostics.push(ValidationDiagnostic {
                    code: "NEAR_CONNECTIVITY_GAP",
                    severity: DiagnosticSeverity::Warning,
                    message: "endpoints are near-connected but not coincident".into(),
                    entity_indices: vec![endpoints[first].entity, endpoints[second].entity],
                    handles: vec![
                        model.entities()[endpoints[first].entity]
                            .handle()
                            .map(str::to_string),
                        model.entities()[endpoints[second].entity]
                            .handle()
                            .map(str::to_string),
                    ],
                    layers: vec![
                        endpoints[first].layer.clone(),
                        endpoints[second].layer.clone(),
                    ],
                    distance: Some(distance),
                    tolerance: tolerance.linear,
                });
            }
        }
    }
    diagnostics
}

#[derive(Clone)]
struct Endpoint {
    entity: usize,
    point: crate::point::Point2,
    layer: String,
}

fn endpoint_list(model: &GeometryModel) -> Vec<Endpoint> {
    let mut result = Vec::new();
    for (entity, value) in model.entities().iter().enumerate() {
        match &value.primitive {
            GeometryPrimitive::Line(line) => {
                result.push(Endpoint {
                    entity,
                    point: line.start,
                    layer: value.layer().into(),
                });
                result.push(Endpoint {
                    entity,
                    point: line.end,
                    layer: value.layer().into(),
                });
            }
            GeometryPrimitive::Arc(arc) => {
                result.push(Endpoint {
                    entity,
                    point: arc.start_point(),
                    layer: value.layer().into(),
                });
                result.push(Endpoint {
                    entity,
                    point: arc.end_point(),
                    layer: value.layer().into(),
                });
            }
            GeometryPrimitive::Polyline(polyline) if !polyline.is_closed() => {
                result.push(Endpoint {
                    entity,
                    point: polyline.vertices()[0].point(),
                    layer: value.layer().into(),
                });
                result.push(Endpoint {
                    entity,
                    point: polyline.vertices().last().expect("validated").point(),
                    layer: value.layer().into(),
                });
            }
            _ => {}
        }
    }
    result
}

fn detect_entity_pair(
    model: &GeometryModel,
    first: usize,
    second: usize,
    tolerance: &GeometricTolerance,
    diagnostics: &mut Vec<ValidationDiagnostic>,
) {
    let result = primitive_intersection(
        &model.entities()[first].primitive,
        &model.entities()[second].primitive,
        tolerance,
    );
    if let IntersectionResult::Unsupported { combination } = result {
        add_diagnostic(
            diagnostics,
            "UNSUPPORTED_INTERSECTION",
            DiagnosticSeverity::Info,
            format!("intersection combination is unsupported: {combination}"),
            &[first, second],
            model,
            tolerance,
            None,
        );
        return;
    }
    if matches!(
        result,
        IntersectionResult::Overlap | IntersectionResult::Coincident
    ) {
        add_diagnostic(
            diagnostics,
            if matches!(result, IntersectionResult::Coincident) {
                "GEOMETRY_DUPLICATE"
            } else {
                "GEOMETRY_OVERLAP"
            },
            DiagnosticSeverity::Warning,
            "entities overlap or are coincident".into(),
            &[first, second],
            model,
            tolerance,
            None,
        );
    }

    fn primitive_intersection(
        first: &GeometryPrimitive,
        second: &GeometryPrimitive,
        tolerance: &GeometricTolerance,
    ) -> IntersectionResult {
        match (first, second) {
            (GeometryPrimitive::Circle(first), GeometryPrimitive::Circle(second)) => {
                circle_circle(first, second, tolerance)
            }
            (GeometryPrimitive::Circle(circle), GeometryPrimitive::Line(line))
            | (GeometryPrimitive::Line(line), GeometryPrimitive::Circle(circle)) => {
                line_circle(line, circle, tolerance)
            }
            (GeometryPrimitive::Circle(circle), GeometryPrimitive::Arc(arc))
            | (GeometryPrimitive::Arc(arc), GeometryPrimitive::Circle(circle)) => {
                let directed = crate::polyline::DirectedArc2 {
                    center: arc.center,
                    radius: arc.radius,
                    start_angle_rad: arc.start_angle_rad,
                    signed_sweep_rad: arc.sweep_angle_rad(),
                };
                circle_arc(circle, &directed, tolerance)
            }
            (GeometryPrimitive::Circle(circle), GeometryPrimitive::Polyline(polyline))
            | (GeometryPrimitive::Polyline(polyline), GeometryPrimitive::Circle(circle)) => {
                let mut saw_point = None;
                let mut saw_tangent = None;
                for segment in polyline.segments() {
                    let result = intersect_circle_segment(circle, &segment, tolerance);
                    match result {
                        IntersectionResult::Overlap | IntersectionResult::Coincident => {
                            return result
                        }
                        IntersectionResult::Tangent(point) => saw_tangent = Some(point),
                        IntersectionResult::Point(point) => saw_point = Some(point),
                        IntersectionResult::TwoPoints(points) => {
                            return IntersectionResult::TwoPoints(points)
                        }
                        IntersectionResult::None | IntersectionResult::Unsupported { .. } => {}
                    }
                }
                saw_tangent
                    .map(IntersectionResult::Tangent)
                    .or_else(|| saw_point.map(IntersectionResult::Point))
                    .unwrap_or(IntersectionResult::None)
            }
            _ => {
                let first_segments = primitive_segments(first);
                let second_segments = primitive_segments(second);
                if first_segments.is_empty() || second_segments.is_empty() {
                    return IntersectionResult::Unsupported {
                        combination: "circle with circle/arc/polyline only",
                    };
                }

                let mut saw_point = None;
                let mut saw_tangent = None;
                for first_segment in &first_segments {
                    for second_segment in &second_segments {
                        let result = intersect_segments(first_segment, second_segment, tolerance);
                        match result {
                            IntersectionResult::Coincident => return result,
                            IntersectionResult::Overlap => return result,
                            IntersectionResult::Tangent(point) => saw_tangent = Some(point),
                            IntersectionResult::Point(point) => saw_point = Some(point),
                            IntersectionResult::TwoPoints(points) => {
                                return IntersectionResult::TwoPoints(points)
                            }
                            IntersectionResult::None | IntersectionResult::Unsupported { .. } => {}
                        }
                    }
                }
                saw_tangent
                    .map(IntersectionResult::Tangent)
                    .or_else(|| saw_point.map(IntersectionResult::Point))
                    .unwrap_or(IntersectionResult::None)
            }
        }
    }

    fn primitive_segments(primitive: &GeometryPrimitive) -> Vec<PolylineSegment2> {
        match primitive {
            GeometryPrimitive::Line(line) => vec![PolylineSegment2::Line {
                start: line.start,
                end: line.end,
            }],
            GeometryPrimitive::Arc(arc) => {
                vec![PolylineSegment2::Arc(crate::polyline::DirectedArc2 {
                    center: arc.center,
                    radius: arc.radius,
                    start_angle_rad: arc.start_angle_rad,
                    signed_sweep_rad: arc.sweep_angle_rad(),
                })]
            }
            GeometryPrimitive::Polyline(polyline) => polyline.segments().collect(),
            GeometryPrimitive::Circle(_) => Vec::new(),
        }
    }
}

fn intersect_circle_segment(
    circle: &crate::circle::Circle2,
    segment: &PolylineSegment2,
    tolerance: &GeometricTolerance,
) -> IntersectionResult {
    match segment {
        PolylineSegment2::Line { start, end } => line_circle(
            &crate::line::LineSegment2 {
                start: *start,
                end: *end,
            },
            circle,
            tolerance,
        ),
        PolylineSegment2::Arc(arc) => circle_arc(circle, arc, tolerance),
    }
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

fn intersect_segments(
    first: &PolylineSegment2,
    second: &PolylineSegment2,
    tolerance: &GeometricTolerance,
) -> IntersectionResult {
    match (first, second) {
        (
            PolylineSegment2::Line { start: a, end: b },
            PolylineSegment2::Line { start: c, end: d },
        ) => {
            let first = crate::line::LineSegment2 { start: *a, end: *b };
            let second = crate::line::LineSegment2 { start: *c, end: *d };
            line_line(&first, &second, tolerance)
        }
        (PolylineSegment2::Line { start: a, end: b }, PolylineSegment2::Arc(arc))
        | (PolylineSegment2::Arc(arc), PolylineSegment2::Line { start: a, end: b }) => {
            let line = crate::line::LineSegment2 { start: *a, end: *b };
            line_arc(&line, arc, tolerance)
        }
        (PolylineSegment2::Arc(first), PolylineSegment2::Arc(second)) => {
            arc_arc(first, second, tolerance)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn add_diagnostic(
    diagnostics: &mut Vec<ValidationDiagnostic>,
    code: &'static str,
    severity: DiagnosticSeverity,
    message: String,
    entities: &[usize],
    model: &GeometryModel,
    tolerance: &GeometricTolerance,
    distance: Option<LengthMeter>,
) {
    diagnostics.push(ValidationDiagnostic {
        code,
        severity,
        message,
        entity_indices: entities.to_vec(),
        handles: entities
            .iter()
            .map(|index| model.entities()[*index].handle().map(str::to_string))
            .collect(),
        layers: entities
            .iter()
            .map(|index| model.entities()[*index].layer().to_string())
            .collect(),
        distance,
        tolerance: tolerance.linear,
    });
}
