use crate::entity::{GeometryModel, GeometryPrimitive};
use crate::intersection::{
    arc_arc, circle_circle, line_arc, line_circle, line_line, IntersectionResult,
};
use crate::polyline::PolylineSegment2;
use crate::tolerance::GeometricTolerance;
use cemp_units::LengthMeter;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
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

#[derive(Debug, Clone, PartialEq, Default)]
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
                    if first + 1 == second
                        || (polyline.is_closed() && first == 0 && second + 1 == segments.len())
                    {
                        continue;
                    }
                    let result = intersect_segments(&segments[first], &segments[second], tolerance);
                    if !matches!(result, IntersectionResult::None) {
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
    let result = match (
        &model.entities()[first].primitive,
        &model.entities()[second].primitive,
    ) {
        (GeometryPrimitive::Line(a), GeometryPrimitive::Line(b)) => line_line(a, b, tolerance),
        (GeometryPrimitive::Line(line), GeometryPrimitive::Circle(circle))
        | (GeometryPrimitive::Circle(circle), GeometryPrimitive::Line(line)) => {
            line_circle(line, circle, tolerance)
        }
        (GeometryPrimitive::Line(line), GeometryPrimitive::Arc(arc))
        | (GeometryPrimitive::Arc(arc), GeometryPrimitive::Line(line)) => {
            crate::intersection::line_arc2(line, arc, tolerance)
        }
        (GeometryPrimitive::Arc(first), GeometryPrimitive::Arc(second)) => {
            let first = crate::polyline::DirectedArc2 {
                center: first.center,
                radius: first.radius,
                start_angle_rad: first.start_angle_rad,
                signed_sweep_rad: first.sweep_angle_rad(),
            };
            let second = crate::polyline::DirectedArc2 {
                center: second.center,
                radius: second.radius,
                start_angle_rad: second.start_angle_rad,
                signed_sweep_rad: second.sweep_angle_rad(),
            };
            arc_arc(&first, &second, tolerance)
        }
        (GeometryPrimitive::Circle(first), GeometryPrimitive::Circle(second)) => {
            circle_circle(first, second, tolerance)
        }
        _ => IntersectionResult::None,
    };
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
