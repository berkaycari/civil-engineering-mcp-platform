//! M5.3 Drawing Inspection & DXF Comparison Feasibility Harness Tests.

use cemp_dxf::{DxfDrawingUnits, DxfExportOptions, DxfPolylineEncoding, DxfWriter};
use cemp_geometry::{
    Arc2, Circle2, EntityMetadata, GeometricTolerance, GeometryEntity, GeometryModel,
    GeometryPrimitive, LineSegment2, Point2,
};
use cemp_mcp::workers::{
    AutoCadLayerSummary, DrawingInspectResponse, InspectionEntityCounts, RawArcEntityDto,
    RawAutoCadEntityDto, RawCircleEntityDto, RawLineEntityDto, RawPolylineEntityDto,
    RawPolylineVertexDto, UnsupportedEntityDiagnosticDto,
};
use cemp_mcp::workflows::autocad::{
    compare_native_inspection_with_dxf, convert_raw_inspection_to_cemp, resolve_autocad_units,
    AutocadWorkflowError,
};
use cemp_units::LengthMeter;
use std::collections::BTreeMap;

#[test]
fn test_unit_resolution_and_scaling_matrix() {
    // Standard AutoCAD INSUNITS codes
    let (u_mm, s_mm) = resolve_autocad_units(4, None).expect("mm");
    assert_eq!(u_mm, DxfDrawingUnits::Millimeters);
    assert!((s_mm - 0.001).abs() < 1e-9);

    let (u_m, s_m) = resolve_autocad_units(6, None).expect("m");
    assert_eq!(u_m, DxfDrawingUnits::Meters);
    assert!((s_m - 1.0).abs() < 1e-9);

    let (u_cm, s_cm) = resolve_autocad_units(5, None).expect("cm");
    assert_eq!(u_cm, DxfDrawingUnits::Centimeters);
    assert!((s_cm - 0.01).abs() < 1e-9);

    let (u_in, s_in) = resolve_autocad_units(1, None).expect("in");
    assert_eq!(u_in, DxfDrawingUnits::Inches);
    assert!((s_in - 0.0254).abs() < 1e-9);

    let (u_ft, s_ft) = resolve_autocad_units(2, None).expect("ft");
    assert_eq!(u_ft, DxfDrawingUnits::Feet);
    assert!((s_ft - 0.3048).abs() < 1e-9);

    // Unitless INSUNITS = 0 requires override
    assert!(matches!(
        resolve_autocad_units(0, None),
        Err(AutocadWorkflowError::UnitlessWithoutOverride)
    ));

    let (u_override, s_override) =
        resolve_autocad_units(0, Some("Millimeters")).expect("override mm");
    assert_eq!(u_override, DxfDrawingUnits::Millimeters);
    assert!((s_override - 0.001).abs() < 1e-9);

    let (u_override_m, s_override_m) = resolve_autocad_units(0, Some("m")).expect("override m");
    assert_eq!(u_override_m, DxfDrawingUnits::Meters);
    assert!((s_override_m - 1.0).abs() < 1e-9);

    // Invalid override
    assert!(matches!(
        resolve_autocad_units(0, Some("Parsecs")),
        Err(AutocadWorkflowError::UnknownUnitOverride(_))
    ));

    // Unsupported code
    assert!(matches!(
        resolve_autocad_units(99, None),
        Err(AutocadWorkflowError::UnsupportedDrawingUnits(99))
    ));
}

#[test]
fn test_strict_count_reconciliation() {
    let mut counts = InspectionEntityCounts {
        total_entities: 10,
        supported_entities: 5,
        unsupported_entities: 3,
        skipped_entities: 2,
        counts_by_type: BTreeMap::new(),
    };
    assert!(counts.reconciles(), "5 + 3 + 2 == 10 must reconcile");

    counts.skipped_entities = 1;
    assert!(!counts.reconciles(), "5 + 3 + 1 != 10 must NOT reconcile");

    let raw = DrawingInspectResponse {
        product_name: "AutoCAD 2027".to_string(),
        product_version: "26.0.0".to_string(),
        instance_id: "inst-1".to_string(),
        document_id: "doc-1".to_string(),
        document_name: "test.dwg".to_string(),
        document_path: None,
        is_active: true,
        is_read_only: false,
        insunits_code: 4, // mm
        insunits_name: "Millimeters".to_string(),
        unit_source: "INSUNITS".to_string(),
        coordinate_system: "WCS".to_string(),
        dbmod: 0,
        edit_counter: 0,
        drawing_state_digest: "digest1".to_string(),
        layers: vec![],
        counts,
        entities: vec![],
        unsupported_entities: vec![],
        has_more: false,
        continuation_token: None,
    };

    let result = convert_raw_inspection_to_cemp(&raw, None);
    assert!(matches!(
        result,
        Err(AutocadWorkflowError::CountReconciliationMismatch { .. })
    ));
}

#[test]
fn test_geometry_conversion_lines_circles_arcs_polylines() {
    let counts = InspectionEntityCounts {
        total_entities: 4,
        supported_entities: 4,
        unsupported_entities: 0,
        skipped_entities: 0,
        counts_by_type: BTreeMap::new(),
    };

    let raw = DrawingInspectResponse {
        product_name: "AutoCAD 2027".to_string(),
        product_version: "26.0.0".to_string(),
        instance_id: "inst-1".to_string(),
        document_id: "doc-1".to_string(),
        document_name: "test.dwg".to_string(),
        document_path: None,
        is_active: true,
        is_read_only: false,
        insunits_code: 4, // mm (scale = 0.001)
        insunits_name: "Millimeters".to_string(),
        unit_source: "INSUNITS".to_string(),
        coordinate_system: "WCS".to_string(),
        dbmod: 0,
        edit_counter: 0,
        drawing_state_digest: "digest1".to_string(),
        layers: vec![AutoCadLayerSummary {
            name: "BEAMS".to_string(),
            is_off: false,
            is_frozen: false,
            is_locked: false,
            color_index: 3,
            linetype: "Continuous".to_string(),
        }],
        counts,
        entities: vec![
            // 1. Line: (0, 0) -> (5000, 0) mm => (0, 0) -> (5, 0) m
            RawAutoCadEntityDto {
                handle: "H1".to_string(),
                entity_type: "LINE".to_string(),
                layer: "BEAMS".to_string(),
                color_index: Some(3),
                coordinate_space: "WCS".to_string(),
                line: Some(RawLineEntityDto {
                    start: vec![0.0, 0.0, 0.0],
                    end: vec![5000.0, 0.0, 0.0],
                }),
                circle: None,
                arc: None,
                polyline: None,
            },
            // 2. Circle: center (2000, 2000) mm, radius 500 mm => (2, 2) m, r = 0.5 m
            RawAutoCadEntityDto {
                handle: "H2".to_string(),
                entity_type: "CIRCLE".to_string(),
                layer: "COLUMNS".to_string(),
                color_index: None,
                coordinate_space: "WCS".to_string(),
                line: None,
                circle: Some(RawCircleEntityDto {
                    center: vec![2000.0, 2000.0, 0.0],
                    radius: 500.0,
                    normal: vec![0.0, 0.0, 1.0],
                }),
                arc: None,
                polyline: None,
            },
            // 3. Arc: center (0, 0), r = 1000 mm, 0 to PI/2
            RawAutoCadEntityDto {
                handle: "H3".to_string(),
                entity_type: "ARC".to_string(),
                layer: "WALLS".to_string(),
                color_index: None,
                coordinate_space: "WCS".to_string(),
                line: None,
                circle: None,
                arc: Some(RawArcEntityDto {
                    center: vec![0.0, 0.0, 0.0],
                    radius: 1000.0,
                    start_angle_rad: 0.0,
                    end_angle_rad: std::f64::consts::FRAC_PI_2,
                    start_point: vec![1000.0, 0.0, 0.0],
                    end_point: vec![0.0, 1000.0, 0.0],
                    normal: vec![0.0, 0.0, 1.0],
                }),
                polyline: None,
            },
            // 4. LWPolyline: rectangle (0,0) -> (3000,0) -> (3000,2000) -> (0,2000) closed
            RawAutoCadEntityDto {
                handle: "H4".to_string(),
                entity_type: "LWPOLYLINE".to_string(),
                layer: "SLABS".to_string(),
                color_index: None,
                coordinate_space: "WCS".to_string(),
                line: None,
                circle: None,
                arc: None,
                polyline: Some(RawPolylineEntityDto {
                    vertices: vec![
                        RawPolylineVertexDto {
                            x: 0.0,
                            y: 0.0,
                            bulge: 0.0,
                        },
                        RawPolylineVertexDto {
                            x: 3000.0,
                            y: 0.0,
                            bulge: 0.0,
                        },
                        RawPolylineVertexDto {
                            x: 3000.0,
                            y: 2000.0,
                            bulge: 0.0,
                        },
                        RawPolylineVertexDto {
                            x: 0.0,
                            y: 2000.0,
                            bulge: 0.0,
                        },
                    ],
                    is_closed: true,
                    elevation: 0.0,
                    constant_width: 0.0,
                    normal: vec![0.0, 0.0, 1.0],
                }),
            },
        ],
        unsupported_entities: vec![],
        has_more: false,
        continuation_token: None,
    };

    let model = convert_raw_inspection_to_cemp(&raw, None).expect("conversion succeeds");
    assert_eq!(model.entities().len(), 4);

    // Verify Line: 5.0 meters long
    let ent_line = &model.entities()[0];
    assert_eq!(ent_line.metadata.handle.as_deref(), Some("H1"));
    assert_eq!(ent_line.metadata.layer, "BEAMS");
    assert_eq!(ent_line.metadata.color, Some(3));
    if let GeometryPrimitive::Line(l) = &ent_line.primitive {
        assert!((l.length().value() - 5.0).abs() < 1e-6);
    } else {
        panic!("Expected Line primitive");
    }

    // Verify Circle: radius 0.5 meters
    let ent_circle = &model.entities()[1];
    assert_eq!(ent_circle.metadata.handle.as_deref(), Some("H2"));
    if let GeometryPrimitive::Circle(c) = &ent_circle.primitive {
        assert!((c.radius.value() - 0.5).abs() < 1e-6);
        assert!((c.center.x.value() - 2.0).abs() < 1e-6);
        assert!((c.center.y.value() - 2.0).abs() < 1e-6);
    } else {
        panic!("Expected Circle primitive");
    }

    // Verify Arc: radius 1.0 meter, sweep 90 degrees
    let ent_arc = &model.entities()[2];
    assert_eq!(ent_arc.metadata.handle.as_deref(), Some("H3"));
    if let GeometryPrimitive::Arc(a) = &ent_arc.primitive {
        assert!((a.radius.value() - 1.0).abs() < 1e-6);
        assert!((a.sweep_angle_rad() - std::f64::consts::FRAC_PI_2).abs() < 1e-6);
    } else {
        panic!("Expected Arc primitive");
    }

    // Verify Polyline: 4 vertices, closed
    let ent_pline = &model.entities()[3];
    assert_eq!(ent_pline.metadata.handle.as_deref(), Some("H4"));
    if let GeometryPrimitive::Polyline(p) = &ent_pline.primitive {
        assert!(p.is_closed());
        assert_eq!(p.vertices().len(), 4);
    } else {
        panic!("Expected Polyline primitive");
    }

    // Verify Model Bounding Box: min (0, 0), max (5.0, 2.0)
    let bbox = model.bounding_box().expect("bounding box");
    assert!((bbox.min.x.value() - 0.0).abs() < 1e-4);
    assert!((bbox.max.x.value() - 5.0).abs() < 1e-4);
}

#[test]
fn test_unsupported_entity_diagnostics_preservation() {
    let counts = InspectionEntityCounts {
        total_entities: 3,
        supported_entities: 1,
        unsupported_entities: 2,
        skipped_entities: 0,
        counts_by_type: BTreeMap::from([
            ("LINE".to_string(), 1),
            ("TEXT".to_string(), 1),
            ("HATCH".to_string(), 1),
        ]),
    };

    let raw = DrawingInspectResponse {
        product_name: "AutoCAD 2027".to_string(),
        product_version: "26.0.0".to_string(),
        instance_id: "inst-1".to_string(),
        document_id: "doc-1".to_string(),
        document_name: "test.dwg".to_string(),
        document_path: None,
        is_active: true,
        is_read_only: false,
        insunits_code: 6, // m
        insunits_name: "Meters".to_string(),
        unit_source: "INSUNITS".to_string(),
        coordinate_system: "WCS".to_string(),
        dbmod: 0,
        edit_counter: 0,
        drawing_state_digest: "digest1".to_string(),
        layers: vec![],
        counts,
        entities: vec![RawAutoCadEntityDto {
            handle: "1".to_string(),
            entity_type: "LINE".to_string(),
            layer: "0".to_string(),
            color_index: None,
            coordinate_space: "WCS".to_string(),
            line: Some(RawLineEntityDto {
                start: vec![0.0, 0.0, 0.0],
                end: vec![1.0, 1.0, 0.0],
            }),
            circle: None,
            arc: None,
            polyline: None,
        }],
        unsupported_entities: vec![
            UnsupportedEntityDiagnosticDto {
                handle: "2".to_string(),
                entity_type: "TEXT".to_string(),
                layer: "ANNOTATIONS".to_string(),
                reason_code: "UNSUPPORTED_ENTITY_TYPE".to_string(),
                message: "Text entities are not supported in M5.3".to_string(),
            },
            UnsupportedEntityDiagnosticDto {
                handle: "3".to_string(),
                entity_type: "HATCH".to_string(),
                layer: "PATTERNS".to_string(),
                reason_code: "UNSUPPORTED_ENTITY_TYPE".to_string(),
                message: "Hatch entities are not supported in M5.3".to_string(),
            },
        ],
        has_more: false,
        continuation_token: None,
    };

    let model = convert_raw_inspection_to_cemp(&raw, None).expect("conversion succeeds");
    assert_eq!(model.entities().len(), 1);
    assert_eq!(raw.unsupported_entities.len(), 2);
    assert_eq!(
        raw.unsupported_entities[0].reason_code,
        "UNSUPPORTED_ENTITY_TYPE"
    );
}

#[test]
fn test_native_inspection_vs_headless_dxf_comparison_harness() {
    let tol = GeometricTolerance::default();

    // 1. Build a synthetic GeometryModel representing native inspection output (in SI meters)
    let mut native_model = GeometryModel::new();

    let line = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        Point2::from_xy_meters(10.0, 0.0).unwrap(),
    )
    .unwrap();
    native_model.add_entity(GeometryEntity::new(
        GeometryPrimitive::Line(line),
        EntityMetadata::new("BEAMS"),
    ));

    let circle = Circle2::new(
        Point2::from_xy_meters(5.0, 5.0).unwrap(),
        LengthMeter::new(2.5),
    )
    .unwrap();
    native_model.add_entity(GeometryEntity::new(
        GeometryPrimitive::Circle(circle),
        EntityMetadata::new("COLUMNS"),
    ));

    let arc = Arc2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        LengthMeter::new(5.0),
        0.0,
        std::f64::consts::FRAC_PI_2,
    )
    .unwrap();
    native_model.add_entity(GeometryEntity::new(
        GeometryPrimitive::Arc(arc),
        EntityMetadata::new("WALLS"),
    ));

    // 2. Export this model to a DXF byte buffer using CEMP DXF writer
    let mut dxf_bytes = Vec::new();
    DxfWriter::write_to_writer(
        &native_model,
        &mut dxf_bytes,
        &DxfExportOptions {
            units: DxfDrawingUnits::Meters,
            polyline_encoding: DxfPolylineEncoding::Lightweight,
        },
    )
    .expect("write DXF");

    // 3. Compare native model vs DXF export using our feasibility harness
    let comparison = compare_native_inspection_with_dxf(
        &native_model,
        &dxf_bytes,
        Some(DxfDrawingUnits::Meters),
        &tol,
    )
    .expect("comparison succeeds");

    assert!(
        comparison.matched,
        "Native inspection must match headless DXF import"
    );
    assert_eq!(comparison.total_native_entities, 3);
    assert_eq!(comparison.total_dxf_entities, 3);
    assert!(comparison.bounding_box_matched);
    assert!(comparison.max_linear_deviation_m < 1e-4);
    assert!(comparison.diagnostics.is_empty());
}
