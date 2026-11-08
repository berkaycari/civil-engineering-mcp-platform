use crate::arc::Arc2;
use crate::circle::Circle2;
use crate::line::LineSegment2;
use crate::point::Point2;
use crate::polyline::DirectedArc2;
use crate::tolerance::{normalize_angle, GeometricTolerance};
use std::f64::consts::{PI, TAU};

#[derive(Debug, Clone, PartialEq)]
pub enum IntersectionResult {
    None,
    Unsupported { combination: &'static str },
    Point(Point2),
    TwoPoints([Point2; 2]),
    Tangent(Point2),
    Overlap,
    Coincident,
}

pub fn line_line(
    first: &LineSegment2,
    second: &LineSegment2,
    tol: &GeometricTolerance,
) -> IntersectionResult {
    let ax = first.start.x.value();
    let ay = first.start.y.value();
    let bx = first.end.x.value();
    let by = first.end.y.value();
    let cx = second.start.x.value();
    let cy = second.start.y.value();
    let dx = second.end.x.value();
    let dy = second.end.y.value();
    let r_x = bx - ax;
    let r_y = by - ay;
    let s_x = dx - cx;
    let s_y = dy - cy;
    let denominator = r_x * s_y - r_y * s_x;
    let cross = (cx - ax) * r_y - (cy - ay) * r_x;
    let characteristic = r_x
        .hypot(r_y)
        .max(s_x.hypot(s_y))
        .max((cx - ax).hypot(cy - ay));
    let eps = tol.squared_epsilon(characteristic);
    if denominator.abs() <= eps {
        if cross.abs() > eps {
            return IntersectionResult::None;
        }
        let length_sq = r_x * r_x + r_y * r_y;
        if length_sq <= tol.squared_epsilon(length_sq.sqrt()) {
            return if first.start.approx_eq(&second.start, tol) {
                IntersectionResult::Point(first.start)
            } else {
                IntersectionResult::None
            };
        }
        let t0 = ((cx - ax) * r_x + (cy - ay) * r_y) / length_sq;
        let t1 = ((dx - ax) * r_x + (dy - ay) * r_y) / length_sq;
        let min_t = t0.min(t1).max(0.0);
        let max_t = t0.max(t1).min(1.0);
        if max_t < min_t - tol.relative {
            IntersectionResult::None
        } else if (max_t - min_t).abs() <= tol.parameter_epsilon(length_sq.sqrt()) {
            point_on_line(first, min_t).map_or(IntersectionResult::None, IntersectionResult::Point)
        } else {
            IntersectionResult::Overlap
        }
    } else {
        let t = ((cx - ax) * s_y - (cy - ay) * s_x) / denominator;
        let u = ((cx - ax) * r_y - (cy - ay) * r_x) / denominator;
        let parameter_epsilon = tol.parameter_epsilon(characteristic);
        if t < -parameter_epsilon
            || t > 1.0 + parameter_epsilon
            || u < -parameter_epsilon
            || u > 1.0 + parameter_epsilon
        {
            IntersectionResult::None
        } else {
            point_on_line(first, t).map_or(IntersectionResult::None, IntersectionResult::Point)
        }
    }
}

pub fn line_circle(
    line: &LineSegment2,
    circle: &Circle2,
    tol: &GeometricTolerance,
) -> IntersectionResult {
    let dx = line.end.x.value() - line.start.x.value();
    let dy = line.end.y.value() - line.start.y.value();
    let fx = line.start.x.value() - circle.center.x.value();
    let fy = line.start.y.value() - circle.center.y.value();
    let length = dx.hypot(dy);
    if length <= tol.linear.value() {
        let distance = fx.hypot(fy);
        let radial_error = (distance - circle.radius.value()).abs();
        return if radial_error <= tol.comparison_epsilon(circle.radius.value()) {
            IntersectionResult::Point(line.start)
        } else {
            IntersectionResult::None
        };
    }
    let projection = -(fx * dx + fy * dy) / (length * length);
    let closest_x = fx + projection * dx;
    let closest_y = fy + projection * dy;
    let distance = closest_x.hypot(closest_y);
    let radial_error = (distance - circle.radius.value()).abs();
    let parameter_epsilon = tol.parameter_epsilon(length);
    if radial_error <= tol.comparison_epsilon(circle.radius.value()) {
        let tangent_parameter = -(fx * dx + fy * dy) / (length * length);
        return if (-parameter_epsilon..=1.0 + parameter_epsilon).contains(&tangent_parameter) {
            point_on_line(line, tangent_parameter)
                .map_or(IntersectionResult::None, IntersectionResult::Tangent)
        } else {
            IntersectionResult::None
        };
    }
    if distance > circle.radius.value() + tol.comparison_epsilon(circle.radius.value()) {
        return IntersectionResult::None;
    }
    let half_chord = (circle.radius.value().powi(2) - distance.powi(2))
        .max(0.0)
        .sqrt();
    let unit_x = dx / length;
    let unit_y = dy / length;
    let center_projection = (circle.center.x.value() - line.start.x.value()) * unit_x
        + (circle.center.y.value() - line.start.y.value()) * unit_y;
    let t1 = (center_projection - half_chord) / length;
    let t2 = (center_projection + half_chord) / length;
    let mut points = Vec::new();
    for t in [t1, t2] {
        if (-parameter_epsilon..=1.0 + parameter_epsilon).contains(&t) {
            if let Some(point) = point_on_line(line, t) {
                points.push(point);
            }
        }
    }
    match points.as_slice() {
        [] => IntersectionResult::None,
        [point] => IntersectionResult::Point(*point),
        [first, second] => IntersectionResult::TwoPoints([*first, *second]),
        _ => IntersectionResult::None,
    }
}

pub fn circle_circle(
    first: &Circle2,
    second: &Circle2,
    tol: &GeometricTolerance,
) -> IntersectionResult {
    let dx = second.center.x.value() - first.center.x.value();
    let dy = second.center.y.value() - first.center.y.value();
    let distance = dx.hypot(dy);
    let r1 = first.radius.value();
    let r2 = second.radius.value();
    let eps = tol.comparison_epsilon(distance.max(r1).max(r2));
    if distance <= eps && (r1 - r2).abs() <= eps {
        return IntersectionResult::Coincident;
    }
    if distance > r1 + r2 + eps || distance < (r1 - r2).abs() - eps || distance <= eps {
        return IntersectionResult::None;
    }
    let along = (r1 * r1 - r2 * r2 + distance * distance) / (2.0 * distance);
    let height_sq = r1 * r1 - along * along;
    let base_x = first.center.x.value() + along * dx / distance;
    let base_y = first.center.y.value() + along * dy / distance;
    if height_sq.abs() <= tol.squared_epsilon(r1.max(r2)) {
        return Point2::from_xy_meters(base_x, base_y)
            .map_or(IntersectionResult::None, IntersectionResult::Tangent);
    }
    if height_sq < 0.0 {
        return IntersectionResult::None;
    }
    let height = height_sq.sqrt();
    let offset_x = -dy * height / distance;
    let offset_y = dx * height / distance;
    let p1 = Point2::from_xy_meters(base_x + offset_x, base_y + offset_y);
    let p2 = Point2::from_xy_meters(base_x - offset_x, base_y - offset_y);
    match (p1, p2) {
        (Ok(first), Ok(second)) => IntersectionResult::TwoPoints([first, second]),
        _ => IntersectionResult::None,
    }
}

pub fn line_arc(
    line: &LineSegment2,
    arc: &DirectedArc2,
    tol: &GeometricTolerance,
) -> IntersectionResult {
    let circle = Circle2 {
        center: arc.center,
        radius: arc.radius,
    };
    filter_result(line_circle(line, &circle, tol), |point| {
        point_on_arc(arc, point, tol)
    })
}

pub fn circle_arc(
    circle: &Circle2,
    arc: &DirectedArc2,
    tol: &GeometricTolerance,
) -> IntersectionResult {
    let result = circle_circle(
        circle,
        &Circle2 {
            center: arc.center,
            radius: arc.radius,
        },
        tol,
    );
    if matches!(result, IntersectionResult::Coincident) {
        return IntersectionResult::Overlap;
    }
    filter_result(result, |point| point_on_arc(arc, point, tol))
}

pub fn arc_arc(
    first: &DirectedArc2,
    second: &DirectedArc2,
    tol: &GeometricTolerance,
) -> IntersectionResult {
    let circles = circle_circle(
        &Circle2 {
            center: first.center,
            radius: first.radius,
        },
        &Circle2 {
            center: second.center,
            radius: second.radius,
        },
        tol,
    );
    if matches!(circles, IntersectionResult::Coincident) {
        let first_intervals = arc_ccw_intervals(first);
        let second_intervals = arc_ccw_intervals(second);
        let overlap = interval_intersection_length(&first_intervals, &second_intervals);
        let first_length = first.signed_sweep_rad.abs();
        let second_length = second.signed_sweep_rad.abs();
        if overlap + tol.angular_rad >= first_length && overlap + tol.angular_rad >= second_length {
            return IntersectionResult::Coincident;
        }
        return if overlap > tol.angular_rad {
            IntersectionResult::Overlap
        } else if let Some(point) = shared_arc_endpoint(first, second, tol) {
            IntersectionResult::Point(point)
        } else {
            IntersectionResult::None
        };
    }

    fn arc_ccw_intervals(arc: &DirectedArc2) -> Vec<(f64, f64)> {
        let sweep = arc.signed_sweep_rad.abs().min(TAU);
        let start = normalize_angle(if arc.signed_sweep_rad >= 0.0 {
            arc.start_angle_rad
        } else {
            arc.end_angle_rad()
        });
        let end = start + sweep;
        if end <= TAU {
            vec![(start, end)]
        } else {
            vec![(start, TAU), (0.0, end - TAU)]
        }
    }

    fn interval_intersection_length(first: &[(f64, f64)], second: &[(f64, f64)]) -> f64 {
        first
            .iter()
            .flat_map(|(first_start, first_end)| {
                second.iter().map(move |(second_start, second_end)| {
                    (first_end.min(*second_end) - first_start.max(*second_start)).max(0.0)
                })
            })
            .sum()
    }

    fn shared_arc_endpoint(
        first: &DirectedArc2,
        second: &DirectedArc2,
        tol: &GeometricTolerance,
    ) -> Option<Point2> {
        [first.start_point(), first.end_point()]
            .into_iter()
            .find(|point| point_on_arc(second, *point, tol))
            .or_else(|| {
                [second.start_point(), second.end_point()]
                    .into_iter()
                    .find(|point| point_on_arc(first, *point, tol))
            })
    }
    filter_result(circles, |point| {
        point_on_arc(first, point, tol) && point_on_arc(second, point, tol)
    })
}

pub fn line_arc2(line: &LineSegment2, arc: &Arc2, tol: &GeometricTolerance) -> IntersectionResult {
    let directed = DirectedArc2 {
        center: arc.center,
        radius: arc.radius,
        start_angle_rad: arc.start_angle_rad,
        signed_sweep_rad: arc.sweep_angle_rad(),
    };
    line_arc(line, &directed, tol)
}

fn filter_result(
    result: IntersectionResult,
    predicate: impl Fn(Point2) -> bool,
) -> IntersectionResult {
    let was_tangent = matches!(result, IntersectionResult::Tangent(_));
    let points: Vec<_> = match result {
        IntersectionResult::Point(point) | IntersectionResult::Tangent(point) => vec![point],
        IntersectionResult::TwoPoints(points) => points.to_vec(),
        other => return other,
    }
    .into_iter()
    .filter(|point| predicate(*point))
    .collect();
    match points.as_slice() {
        [] => IntersectionResult::None,
        [point] if was_tangent => IntersectionResult::Tangent(*point),
        [point] => IntersectionResult::Point(*point),
        [first, second] => IntersectionResult::TwoPoints([*first, *second]),
        _ => IntersectionResult::None,
    }
}

fn point_on_line(line: &LineSegment2, parameter: f64) -> Option<Point2> {
    Point2::from_xy_meters(
        line.start.x.value() + parameter * (line.end.x.value() - line.start.x.value()),
        line.start.y.value() + parameter * (line.end.y.value() - line.start.y.value()),
    )
    .ok()
}

fn point_on_arc(arc: &DirectedArc2, point: Point2, tol: &GeometricTolerance) -> bool {
    let angle =
        (point.y.value() - arc.center.y.value()).atan2(point.x.value() - arc.center.x.value());
    let delta = if arc.signed_sweep_rad >= 0.0 {
        (angle - arc.start_angle_rad).rem_euclid(2.0 * PI)
    } else {
        (arc.start_angle_rad - angle).rem_euclid(2.0 * PI)
    };
    delta <= arc.signed_sweep_rad.abs() + tol.angular_rad
}
