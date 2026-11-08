use cemp_geometry::*;
use cemp_units::{Length, LengthMeter, LengthMm};
use std::f64::consts::PI;

#[test]
fn test_point_creation_and_finite_validation() {
    let p = Point2::from_xy_meters(3.0, 4.0).expect("Valid point");
    assert_eq!(p.x.value(), 3.0);
    assert_eq!(p.y.value(), 4.0);

    let p_mm: LengthMm = p.x_as();
    assert_eq!(p_mm.value(), 3000.0);

    let p_nan = Point2::from_xy_meters(f64::NAN, 1.0);
    assert!(matches!(
        p_nan,
        Err(GeometryError::NonFiniteCoordinate { .. })
    ));

    let p_inf = Point2::from_xy_meters(1.0, f64::INFINITY);
    assert!(matches!(
        p_inf,
        Err(GeometryError::NonFiniteCoordinate { .. })
    ));
}

#[test]
fn test_line_line_tolerance_uses_area_dimension() {
    let first = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        Point2::from_xy_meters(0.0001, 0.0).unwrap(),
    )
    .unwrap();
    let second = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.00005).unwrap(),
        Point2::from_xy_meters(0.0001, 0.00005).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        line_line(&first, &second, &GeometricTolerance::default()),
        IntersectionResult::None
    ));
}

#[test]
fn test_arc_arc_filters_disjoint_and_partial_intervals() {
    let center = Point2::from_xy_meters(0.0, 0.0).unwrap();
    let radius = LengthMeter::new(10.0);
    let first = DirectedArc2 {
        center,
        radius,
        start_angle_rad: 0.0,
        signed_sweep_rad: PI / 2.0,
    };
    let disjoint = DirectedArc2 {
        center,
        radius,
        start_angle_rad: PI,
        signed_sweep_rad: PI / 2.0,
    };
    let partial = DirectedArc2 {
        center,
        radius,
        start_angle_rad: PI / 4.0,
        signed_sweep_rad: PI / 2.0,
    };
    assert!(matches!(
        arc_arc(&first, &disjoint, &GeometricTolerance::default()),
        IntersectionResult::None
    ));
    assert!(matches!(
        arc_arc(&first, &first, &GeometricTolerance::default()),
        IntersectionResult::Coincident
    ));
    assert!(matches!(
        arc_arc(&first, &partial, &GeometricTolerance::default()),
        IntersectionResult::Overlap
    ));
}

#[test]
fn test_arc_arc_single_endpoint_contact_is_point() {
    let center = Point2::from_xy_meters(0.0, 0.0).unwrap();
    let radius = LengthMeter::new(10.0);
    let first = DirectedArc2 {
        center,
        radius,
        start_angle_rad: 0.0,
        signed_sweep_rad: PI / 2.0,
    };
    let second = DirectedArc2 {
        center,
        radius,
        start_angle_rad: PI / 2.0,
        signed_sweep_rad: PI / 2.0,
    };
    assert!(matches!(
        arc_arc(&first, &second, &GeometricTolerance::default()),
        IntersectionResult::Point(_)
    ));
}

#[test]
fn test_tangent_classification_survives_line_arc_filtering() {
    let center = Point2::from_xy_meters(0.0, 0.0).unwrap();
    let arc = DirectedArc2 {
        center,
        radius: LengthMeter::new(1.0),
        start_angle_rad: 0.0,
        signed_sweep_rad: PI,
    };
    let line = LineSegment2::new(
        Point2::from_xy_meters(-2.0, 1.0).unwrap(),
        Point2::from_xy_meters(2.0, 1.0).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        line_arc(&line, &arc, &GeometricTolerance::default()),
        IntersectionResult::Tangent(_)
    ));
}

#[test]
fn test_line_circle_intersection_at_segment_endpoint() {
    let line = LineSegment2::new(
        Point2::from_xy_meters(-2.0, 0.0).unwrap(),
        Point2::from_xy_meters(-1.0, 0.0).unwrap(),
    )
    .unwrap();
    let circle = Circle2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        LengthMeter::new(1.0),
    )
    .unwrap();
    assert!(matches!(
        line_circle(&line, &circle, &GeometricTolerance::default()),
        IntersectionResult::Point(point) if point.approx_eq(
            &Point2::from_xy_meters(-1.0, 0.0).unwrap(),
            &GeometricTolerance::default()
        )
    ));
}

#[test]
fn test_reverse_direction_arc_is_duplicate() {
    let center = Point2::from_xy_meters(0.0, 0.0).unwrap();
    let radius = LengthMeter::new(10.0);
    let counterclockwise = DirectedArc2 {
        center,
        radius,
        start_angle_rad: 0.0,
        signed_sweep_rad: PI / 2.0,
    };
    let clockwise = DirectedArc2 {
        center,
        radius,
        start_angle_rad: PI / 2.0,
        signed_sweep_rad: -PI / 2.0,
    };
    assert!(matches!(
        arc_arc(
            &counterclockwise,
            &clockwise,
            &GeometricTolerance::default()
        ),
        IntersectionResult::Coincident
    ));
}

#[test]
fn test_adjacent_bulge_arcs_only_contact_at_shared_vertex() {
    let vertices = vec![
        PolylineVertex2::new(Point2::from_xy_meters(10.0, 0.0).unwrap(), (PI / 8.0).tan()).unwrap(),
        PolylineVertex2::new(Point2::from_xy_meters(0.0, 10.0).unwrap(), (PI / 8.0).tan()).unwrap(),
        PolylineVertex2::new(Point2::from_xy_meters(-10.0, 0.0).unwrap(), 0.0).unwrap(),
    ];
    let polyline = Polyline2::new(vertices, false).unwrap();
    let mut model = GeometryModel::new();
    model.add_entity(GeometryEntity::polyline(polyline));
    let report = validate_model(&model, &GeometricTolerance::default());
    assert!(!report
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == "POLYLINE_SELF_INTERSECTION"));
}

#[test]
fn test_validation_dispatches_circle_line() {
    let mut model = GeometryModel::new();
    let line = LineSegment2::new(
        Point2::from_xy_meters(-2.0, 0.0).unwrap(),
        Point2::from_xy_meters(2.0, 0.0).unwrap(),
    )
    .unwrap();
    let circle = Circle2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        LengthMeter::new(1.0),
    )
    .unwrap();
    model.add_entity(GeometryEntity::circle(circle));
    model.add_entity(GeometryEntity::line(line));
    let report = validate_model(&model, &GeometricTolerance::default());
    assert!(!report
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == "UNSUPPORTED_INTERSECTION"));
}

#[test]
fn test_circle_circle_tangent_and_intersection() {
    let center = Point2::from_xy_meters(0.0, 0.0).unwrap();
    let second_center = Point2::from_xy_meters(2.0, 0.0).unwrap();
    let first = Circle2::new(center, LengthMeter::new(1.0)).unwrap();
    let second = Circle2::new(second_center, LengthMeter::new(1.0)).unwrap();
    assert!(matches!(
        circle_circle(&first, &second, &GeometricTolerance::default()),
        IntersectionResult::Tangent(_)
    ));
}

#[test]
fn test_bulge_area_accepts_custom_tolerance_and_orientation() {
    let vertices = vec![
        PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
        PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 0.0).unwrap(),
        PolylineVertex2::new(Point2::from_xy_meters(2.0, 2.0).unwrap(), 0.0).unwrap(),
        PolylineVertex2::new(Point2::from_xy_meters(0.0, 2.0).unwrap(), 0.0).unwrap(),
    ];
    let clockwise = Polyline2::new(vertices.into_iter().rev().collect(), true).unwrap();
    let tolerance = GeometricTolerance::new(LengthMeter::new(1e-8), 1e-7);
    assert!(
        (closed_polyline_area_with_tolerance(&clockwise, &tolerance)
            .unwrap()
            .value()
            - 4.0)
            .abs()
            < 1e-9
    );
}

#[test]
fn test_point_from_quantities() {
    let p = Point2::from_quantities(Length::millimeters(1500.0), Length::centimeters(200.0))
        .expect("Valid point");
    assert!((p.x.value() - 1.5).abs() < 1e-9);
    assert!((p.y.value() - 2.0).abs() < 1e-9);
}

#[test]
fn test_vector_operations() {
    let v1 = Vector2::from_xy_meters(3.0, 4.0).expect("Valid vector");
    assert_eq!(v1.magnitude().value(), 5.0);

    let (dir_x, dir_y) = v1.normalize().expect("Valid normalization");
    assert!((dir_x - 0.6).abs() < 1e-9);
    assert!((dir_y - 0.8).abs() < 1e-9);

    let v2 = Vector2::from_xy_meters(1.0, 2.0).expect("Valid vector");
    let v3 = v1 + v2;
    assert_eq!(v3.dx.value(), 4.0);
    assert_eq!(v3.dy.value(), 6.0);

    let dot = v1.dot(&v2);
    assert_eq!(dot.value(), 11.0); // 3*1 + 4*2 = 11

    let cross_z = v1.cross_z(&v2);
    assert_eq!(cross_z.value(), 2.0); // 3*2 - 4*1 = 2

    let zero_v = Vector2::zero();
    assert!(matches!(
        zero_v.normalize(),
        Err(GeometryError::ZeroVectorNormalization)
    ));
}

#[test]
fn test_point_vector_affine_arithmetic() {
    let p1 = Point2::from_xy_meters(1.0, 2.0).unwrap();
    let p2 = Point2::from_xy_meters(4.0, 6.0).unwrap();

    let disp = p2 - p1;
    assert_eq!(disp.dx.value(), 3.0);
    assert_eq!(disp.dy.value(), 4.0);

    let p3 = p1 + disp;
    assert_eq!(p3.x.value(), 4.0);
    assert_eq!(p3.y.value(), 6.0);
}

#[test]
fn test_line_length_and_degeneracy() {
    let p1 = Point2::from_xy_meters(0.0, 0.0).unwrap();
    let p2 = Point2::from_xy_meters(3.0, 4.0).unwrap();

    let line = LineSegment2::new(p1, p2).expect("Valid line");
    assert_eq!(line.length().value(), 5.0);

    // Degenerate line segment
    let degenerate = LineSegment2::new(p1, p1);
    assert!(matches!(
        degenerate,
        Err(GeometryError::DegenerateLineSegment { .. })
    ));

    // Custom tolerance
    let tol = GeometricTolerance::new(LengthMeter::new(0.01), 1e-6);
    let p_close = Point2::from_xy_meters(0.005, 0.0).unwrap();
    assert!(matches!(
        LineSegment2::new_with_tolerance(p1, p_close, &tol),
        Err(GeometryError::DegenerateLineSegment { .. })
    ));
}

#[test]
fn test_circle_radius_validation() {
    let c = Point2::from_xy_meters(1.0, 1.0).unwrap();

    // Valid circle
    let circle = Circle2::new(c, LengthMeter::new(2.5)).expect("Valid circle");
    assert_eq!(circle.diameter().value(), 5.0);
    assert!((circle.circumference().value() - 5.0 * PI).abs() < 1e-9);
    assert!((circle.area().value() - PI * 6.25).abs() < 1e-9);

    // Bounding box
    let bbox = circle.bounding_box();
    assert_eq!(bbox.min.x.value(), -1.5);
    assert_eq!(bbox.min.y.value(), -1.5);
    assert_eq!(bbox.max.x.value(), 3.5);
    assert_eq!(bbox.max.y.value(), 3.5);

    // Zero radius
    assert!(matches!(
        Circle2::new(c, LengthMeter::new(0.0)),
        Err(GeometryError::InvalidRadius { .. })
    ));

    // Negative radius
    assert!(matches!(
        Circle2::new(c, LengthMeter::new(-1.0)),
        Err(GeometryError::InvalidRadius { .. })
    ));

    // Non-finite radius
    assert!(matches!(
        Circle2::new(c, LengthMeter::new(f64::NAN)),
        Err(GeometryError::InvalidRadius { .. })
    ));
}

#[test]
fn test_arc_angular_conventions_and_sweep() {
    let c = Point2::from_xy_meters(0.0, 0.0).unwrap();
    let r = LengthMeter::new(10.0);

    // Arc from 0 deg to 90 deg (first quadrant)
    let arc1 = Arc2::from_degrees(c, r, 0.0, 90.0).expect("Valid arc");
    assert!((arc1.start_angle_rad - 0.0).abs() < 1e-9);
    assert!((arc1.end_angle_rad - PI / 2.0).abs() < 1e-9);
    assert!((arc1.sweep_angle_rad() - PI / 2.0).abs() < 1e-9);
    assert!((arc1.length().value() - 5.0 * PI).abs() < 1e-9);

    let start_pt = arc1.start_point();
    assert!((start_pt.x.value() - 10.0).abs() < 1e-9);
    assert!((start_pt.y.value() - 0.0).abs() < 1e-9);

    let end_pt = arc1.end_point();
    assert!((end_pt.x.value() - 0.0).abs() < 1e-9);
    assert!((end_pt.y.value() - 10.0).abs() < 1e-9);

    // Arc crossing 0 radians (e.g. 350 deg to 10 deg -> 20 deg sweep)
    let arc2 = Arc2::from_degrees(c, r, 350.0, 10.0).expect("Valid arc across zero");
    assert!((arc2.sweep_angle_deg() - 20.0).abs() < 1e-6);

    // Degenerate arc (start == end)
    let degen_arc = Arc2::from_degrees(c, r, 45.0, 45.0);
    assert!(matches!(
        degen_arc,
        Err(GeometryError::DegenerateArcSweep { .. })
    ));
}

#[test]
fn test_arc_bounding_box_cardinal_extremes() {
    let c = Point2::from_xy_meters(0.0, 0.0).unwrap();
    let r = LengthMeter::new(10.0);

    // Arc from 45 deg to 135 deg sweeps through +Y (90 deg)
    let arc = Arc2::from_degrees(c, r, 45.0, 135.0).expect("Valid arc");
    let bbox = arc.bounding_box();

    // Max Y must be 10.0 (extreme at 90 deg)
    assert!((bbox.max.y.value() - 10.0).abs() < 1e-9);
    // Min Y is at 45/135 deg: 10 * sin(45 deg) = 7.0710678...
    assert!((bbox.min.y.value() - 10.0 * (PI / 4.0).sin()).abs() < 1e-6);
    // X ranges from -10*cos(45) to +10*cos(45)
    assert!((bbox.min.x.value() - (-10.0 * (PI / 4.0).cos())).abs() < 1e-6);
    assert!((bbox.max.x.value() - (10.0 * (PI / 4.0).cos())).abs() < 1e-6);
}

#[test]
fn test_bounding_box_operations() {
    let p1 = Point2::from_xy_meters(0.0, 0.0).unwrap();
    let p2 = Point2::from_xy_meters(10.0, 5.0).unwrap();
    let bbox1 = BoundingBox2::new(p1, p2).unwrap();

    assert_eq!(bbox1.width().value(), 10.0);
    assert_eq!(bbox1.height().value(), 5.0);
    assert_eq!(bbox1.area().value(), 50.0);

    let test_in = Point2::from_xy_meters(5.0, 2.5).unwrap();
    let test_out = Point2::from_xy_meters(15.0, 2.5).unwrap();
    assert!(bbox1.contains_point(&test_in));
    assert!(!bbox1.contains_point(&test_out));

    let p3 = Point2::from_xy_meters(8.0, 4.0).unwrap();
    let p4 = Point2::from_xy_meters(12.0, 8.0).unwrap();
    let bbox2 = BoundingBox2::new(p3, p4).unwrap();
    assert!(bbox1.intersects(&bbox2));

    let union_box = bbox1.union(&bbox2);
    assert_eq!(union_box.min.x.value(), 0.0);
    assert_eq!(union_box.min.y.value(), 0.0);
    assert_eq!(union_box.max.x.value(), 12.0);
    assert_eq!(union_box.max.y.value(), 8.0);
}

#[test]
fn test_geometry_entity_and_model() {
    let mut model = GeometryModel::new();

    let line = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        Point2::from_xy_meters(5.0, 0.0).unwrap(),
    )
    .unwrap();
    let circle = Circle2::new(
        Point2::from_xy_meters(2.5, 2.5).unwrap(),
        LengthMeter::new(1.0),
    )
    .unwrap();
    let arc = Arc2::from_degrees(
        Point2::from_xy_meters(2.5, 2.5).unwrap(),
        LengthMeter::new(2.0),
        0.0,
        180.0,
    )
    .unwrap();

    model.add_entity(
        GeometryEntity::line(line)
            .with_layer("BEAMS")
            .with_handle("1A"),
    );
    model.add_entity(
        GeometryEntity::circle(circle)
            .with_layer("COLUMNS")
            .with_handle("1B"),
    );
    model.add_entity(
        GeometryEntity::arc(arc)
            .with_layer("CURVES")
            .with_handle("1C"),
    );

    assert_eq!(model.len(), 3);
    assert_eq!(model.layers(), vec!["BEAMS", "COLUMNS", "CURVES"]);

    let beams = model.filter_by_layer("BEAMS");
    assert_eq!(beams.len(), 1);
    assert_eq!(beams[0].handle(), Some("1A"));

    let composite_bbox = model.bounding_box().expect("Model has entities");
    assert!(composite_bbox.width().value() >= 5.0);
}

#[test]
fn test_polyline_bulge_length_direction_and_extrema() {
    let vertices = vec![
        PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 1.0).unwrap(),
        PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 0.0).unwrap(),
    ];
    let polyline = Polyline2::new(vertices, false).unwrap();
    assert!((polyline.length().value() - PI).abs() < 1e-9);
    let segment = polyline.segments().next().unwrap();
    match segment {
        PolylineSegment2::Arc(arc) => {
            assert!(arc.signed_sweep_rad > 0.0);
            assert!((arc.bounding_box().min.y.value() + 1.0).abs() < 1e-9);
        }
        _ => panic!("expected directed arc"),
    }

    let negative = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), -1.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 0.0).unwrap(),
        ],
        false,
    )
    .unwrap();
    assert!(negative.bounding_box().max.y.value() > 0.99);
}

#[test]
fn test_polyline_validation_and_closed_final_segment() {
    let open = vec![
        PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
        PolylineVertex2::new(Point2::from_xy_meters(1.0, 0.0).unwrap(), 1.0).unwrap(),
    ];
    assert!(matches!(
        Polyline2::new(open, false),
        Err(GeometryError::NonZeroTrailingBulge { .. })
    ));

    let closed = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 2.0).unwrap(), 0.5).unwrap(),
        ],
        true,
    )
    .unwrap();
    assert_eq!(closed.segments().count(), 3);
    assert!(closed.length().value() > 4.0);
}

#[test]
fn test_tolerance_validation_and_scale_aware_comparison() {
    assert!(GeometricTolerance::try_new(LengthMeter::new(-1.0), 1e-6, 1e-9).is_err());
    assert!(GeometricTolerance::try_new(LengthMeter::new(1e-7), f64::NAN, 1e-9).is_err());
    let tolerance = GeometricTolerance::try_new(LengthMeter::new(1e-6), 1e-6, 1e-6).unwrap();
    assert!(tolerance.approx_eq(1_000_000.0, 1_000_000.5));
    assert!(!tolerance.approx_eq(1.0, 1.01));
}

#[test]
fn test_intersection_classifications() {
    let tolerance = GeometricTolerance::default();
    let horizontal = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        Point2::from_xy_meters(2.0, 0.0).unwrap(),
    )
    .unwrap();
    let vertical = LineSegment2::new(
        Point2::from_xy_meters(1.0, -1.0).unwrap(),
        Point2::from_xy_meters(1.0, 1.0).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        cemp_geometry::intersection::line_line(&horizontal, &vertical, &tolerance),
        IntersectionResult::Point(_)
    ));

    let overlap = LineSegment2::new(
        Point2::from_xy_meters(1.0, 0.0).unwrap(),
        Point2::from_xy_meters(3.0, 0.0).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        cemp_geometry::intersection::line_line(&horizontal, &overlap, &tolerance),
        IntersectionResult::Overlap
    ));

    let circle = Circle2::new(Point2::origin(), LengthMeter::new(1.0)).unwrap();
    let tangent = LineSegment2::new(
        Point2::from_xy_meters(-2.0, 1.0).unwrap(),
        Point2::from_xy_meters(2.0, 1.0).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        cemp_geometry::intersection::line_circle(&tangent, &circle, &tolerance),
        IntersectionResult::Tangent(_)
    ));
}

#[test]
fn test_measurement_and_validation_reports() {
    let square = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 2.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 2.0).unwrap(), 0.0).unwrap(),
        ],
        true,
    )
    .unwrap();
    assert!((closed_polyline_area(&square).unwrap().value() - 4.0).abs() < 1e-9);
    assert!(
        (length(&GeometryPrimitive::Polyline(square.clone()))
            .unwrap()
            .value()
            - 8.0)
            .abs()
            < 1e-9
    );
    assert!(area(&GeometryPrimitive::Polyline(square)).is_ok());

    let mut model = GeometryModel::new();
    model.add_entity(
        GeometryEntity::line(horizontal_line(0.0, 0.0, 1.0, 0.0))
            .with_layer("A")
            .with_handle("1"),
    );
    model.add_entity(
        GeometryEntity::line(horizontal_line(1.0 + 5e-8, 0.0, 2.0, 0.0))
            .with_layer("B")
            .with_handle("2"),
    );
    let gaps = detect_gaps(&model, &GeometricTolerance::default());
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].code, "NEAR_CONNECTIVITY_GAP");
}

fn horizontal_line(x1: f64, y1: f64, x2: f64, y2: f64) -> LineSegment2 {
    LineSegment2::new(
        Point2::from_xy_meters(x1, y1).unwrap(),
        Point2::from_xy_meters(x2, y2).unwrap(),
    )
    .unwrap()
}
