use cemp_dxf::*;
use cemp_geometry::*;
use cemp_units::LengthMeter;
use std::f64::consts::PI;
use std::path::PathBuf;
use uuid::Uuid;

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

#[test]
fn test_read_valid_line_mm_conversion() {
    let path = fixtures_dir().join("minimal_line_mm.dxf");
    let options = DxfImportOptions::default();
    let res = DxfReader::read_from_file(&path, &options).expect("Import succeeds");

    assert_eq!(res.units, DxfDrawingUnits::Millimeters);
    assert_eq!(res.model.len(), 1);

    let entity = &res.model.entities()[0];
    assert_eq!(entity.layer(), "GRID_LINES");
    assert_eq!(entity.handle(), Some("1A"));

    match &entity.primitive {
        GeometryPrimitive::Line(line) => {
            // Original DXF was 1000..5000 mm -> in canonical meters: 1.0..5.0 m
            assert_eq!(line.start.x.value(), 1.0);
            assert_eq!(line.start.y.value(), 2.0);
            assert_eq!(line.end.x.value(), 5.0);
            assert_eq!(line.end.y.value(), 2.0);
            assert_eq!(line.length().value(), 4.0);
        }
        _ => panic!("Expected LINE entity"),
    }
}

#[test]
fn test_read_valid_circle_and_arc_m() {
    let path = fixtures_dir().join("minimal_circle_arc_m.dxf");
    let options = DxfImportOptions::default();
    let res = DxfReader::read_from_file(&path, &options).expect("Import succeeds");

    assert_eq!(res.units, DxfDrawingUnits::Meters);
    assert_eq!(res.model.len(), 2);

    let circle_ent = &res.model.entities()[0];
    assert_eq!(circle_ent.layer(), "COLUMNS");
    assert_eq!(circle_ent.handle(), Some("2B"));
    match &circle_ent.primitive {
        GeometryPrimitive::Circle(circle) => {
            assert_eq!(circle.center.x.value(), 10.0);
            assert_eq!(circle.center.y.value(), 15.0);
            assert_eq!(circle.radius.value(), 2.5);
        }
        _ => panic!("Expected CIRCLE entity"),
    }

    let arc_ent = &res.model.entities()[1];
    assert_eq!(arc_ent.layer(), "CURVED_WALL");
    assert_eq!(arc_ent.handle(), Some("3C"));
    match &arc_ent.primitive {
        GeometryPrimitive::Arc(arc) => {
            assert_eq!(arc.center.x.value(), 0.0);
            assert_eq!(arc.center.y.value(), 0.0);
            assert_eq!(arc.radius.value(), 5.0);
            assert!((arc.start_angle_rad - 0.0).abs() < 1e-6);
            assert!((arc.end_angle_rad - PI / 2.0).abs() < 1e-6);
            assert!((arc.sweep_angle_rad() - PI / 2.0).abs() < 1e-6);
        }
        _ => panic!("Expected ARC entity"),
    }
}

#[test]
fn test_unitless_drawing_handling() {
    let path = fixtures_dir().join("unitless_drawing.dxf");

    // Without override -> must fail
    let opts_no_override = DxfImportOptions {
        unit_override: None,
        ..Default::default()
    };
    let err = DxfReader::read_from_file(&path, &opts_no_override);
    assert!(matches!(err, Err(DxfError::UnitlessDrawingWithoutOverride)));

    // With explicit override to Millimeters -> must succeed
    let opts_override_mm = DxfImportOptions {
        unit_override: Some(DxfDrawingUnits::Millimeters),
        ..Default::default()
    };
    let res_mm = DxfReader::read_from_file(&path, &opts_override_mm).expect("Override succeeds");
    assert_eq!(res_mm.units, DxfDrawingUnits::Millimeters);
    let ent = &res_mm.model.entities()[0];
    match &ent.primitive {
        GeometryPrimitive::Line(l) => {
            // 10 units in mm = 0.01 m
            assert_eq!(l.length().value(), 0.01);
        }
        _ => panic!("Expected line"),
    }

    // With explicit override to Meters -> must succeed
    let opts_override_m = DxfImportOptions {
        unit_override: Some(DxfDrawingUnits::Meters),
        ..Default::default()
    };
    let res_m = DxfReader::read_from_file(&path, &opts_override_m).expect("Override succeeds");
    assert_eq!(res_m.units, DxfDrawingUnits::Meters);
    let ent_m = &res_m.model.entities()[0];
    match &ent_m.primitive {
        GeometryPrimitive::Line(l) => {
            // 10 units in m = 10.0 m
            assert_eq!(l.length().value(), 10.0);
        }
        _ => panic!("Expected line"),
    }
}

#[test]
fn test_lwpolyline_import_strict_and_permissive() {
    let path = fixtures_dir().join("unsupported_lwpolyline.dxf");

    let strict_opts = DxfImportOptions {
        policy: ImportPolicy::Strict,
        ..Default::default()
    };
    let strict_res = DxfReader::read_from_file(&path, &strict_opts).expect("Import succeeds");
    assert_eq!(strict_res.model.len(), 2);
    assert!(matches!(
        strict_res.model.entities()[1].primitive,
        GeometryPrimitive::Polyline(_)
    ));
    assert_eq!(strict_res.model.entities()[1].layer(), "SLAB_OUTLINE");
    assert_eq!(strict_res.model.entities()[1].handle(), Some("20"));

    let permissive_opts = DxfImportOptions {
        policy: ImportPolicy::Permissive,
        ..Default::default()
    };
    let perm_res =
        DxfReader::read_from_file(&path, &permissive_opts).expect("Permissive import succeeds");
    assert_eq!(perm_res.model.len(), 2);
    assert!(perm_res.warnings.is_empty());
}

#[test]
fn test_tilted_extrusion_handling() {
    let path = fixtures_dir().join("tilted_extrusion.dxf");

    // Strict mode rejects tilted extrusion
    let strict_opts = DxfImportOptions {
        policy: ImportPolicy::Strict,
        ..Default::default()
    };
    let err = DxfReader::read_from_file(&path, &strict_opts);
    assert!(matches!(
        err,
        Err(DxfError::UnsupportedEntity {
            ref entity_type,
            ref reason,
            ..
        }) if entity_type == "LINE" && reason.contains("extrusion")
    ));

    // Permissive mode skips with warning
    let perm_opts = DxfImportOptions {
        policy: ImportPolicy::Permissive,
        ..Default::default()
    };
    let res = DxfReader::read_from_file(&path, &perm_opts).expect("Permissive import succeeds");
    assert_eq!(res.model.len(), 0);
    assert_eq!(res.warnings.len(), 1);
    assert!(res.warnings[0].reason.contains("extrusion"));
}

#[test]
fn test_non_planar_z_handling() {
    let path = fixtures_dir().join("non_planar_z.dxf");

    // Strict mode rejects non-zero Z
    let strict_opts = DxfImportOptions {
        policy: ImportPolicy::Strict,
        ..Default::default()
    };
    let err = DxfReader::read_from_file(&path, &strict_opts);
    assert!(matches!(
        err,
        Err(DxfError::UnsupportedEntity {
            ref entity_type,
            ref reason,
            ..
        }) if entity_type == "CIRCLE" && reason.contains("Z coordinate")
    ));
}

#[test]
fn test_corrupted_truncated_dxf_handling() {
    let path = fixtures_dir().join("corrupted.dxf");
    let opts = DxfImportOptions::default();
    let res = DxfReader::read_from_file(&path, &opts);
    assert!(matches!(res, Err(DxfError::ParseError(_))));
}

#[test]
fn test_m2_1_vertical_slice_round_trip() {
    // 1. Create in-memory CEMP geometry model
    let mut original_model = GeometryModel::new();

    // 2. Add line, circle, arc
    let line = LineSegment2::new(
        Point2::from_xy_meters(1.5, 2.0).unwrap(),
        Point2::from_xy_meters(5.5, 8.0).unwrap(),
    )
    .unwrap();

    let circle = Circle2::new(
        Point2::from_xy_meters(10.0, 10.0).unwrap(),
        LengthMeter::new(1.25),
    )
    .unwrap();

    let arc = Arc2::from_degrees(
        Point2::from_xy_meters(4.0, 4.0).unwrap(),
        LengthMeter::new(3.0),
        45.0,
        225.0,
    )
    .unwrap();

    // 3. Assign basic layer and handle metadata
    let line_ent = GeometryEntity::line(line)
        .with_layer("STRUCTURAL_BEAMS")
        .with_handle("10A")
        .with_color(1); // Red

    let circle_ent = GeometryEntity::circle(circle)
        .with_layer("STRUCTURAL_COLUMNS")
        .with_handle("10B")
        .with_color(3); // Green

    let arc_ent = GeometryEntity::arc(arc)
        .with_layer("ARCHITECTURAL_WALLS")
        .with_handle("10C")
        .with_color(5); // Blue

    original_model.add_entity(line_ent);
    original_model.add_entity(circle_ent);
    original_model.add_entity(arc_ent);

    // 4. Export to a temporary DXF file (using Millimeters export units)
    let temp_file_path =
        std::env::temp_dir().join(format!("cemp_slice_test_{}.dxf", Uuid::new_v4()));
    let export_options = DxfExportOptions {
        units: DxfDrawingUnits::Millimeters,
        polyline_encoding: DxfPolylineEncoding::Lightweight,
    };

    DxfWriter::write_to_file(&original_model, &temp_file_path, &export_options)
        .expect("Export to file succeeds");

    // Verify file exists and has non-zero size
    let metadata = std::fs::metadata(&temp_file_path).expect("File exists on disk");
    assert!(metadata.len() > 0);

    // 5. Read the exported file back
    let import_options = DxfImportOptions {
        policy: ImportPolicy::Strict,
        unit_override: None, // Must automatically detect Millimeters from $INSUNITS
        tolerance: GeometricTolerance::default(),
    };

    let imported_result = DxfReader::read_from_file(&temp_file_path, &import_options)
        .expect("Read exported file back succeeds");

    // Clean up temporary file
    let _ = std::fs::remove_file(&temp_file_path);

    // 6. Verify units
    assert_eq!(imported_result.units, DxfDrawingUnits::Millimeters);
    let imported_model = imported_result.model;
    assert_eq!(imported_model.len(), 3);

    // 7. Compare the original and imported geometry
    let tol = GeometricTolerance::default();

    // Compare LINE
    let orig_line_ent = &original_model.entities()[0];
    let imp_line_ent = &imported_model.entities()[0];
    assert_eq!(imp_line_ent.layer(), orig_line_ent.layer());
    assert!(imp_line_ent.handle().is_some());
    match (&orig_line_ent.primitive, &imp_line_ent.primitive) {
        (GeometryPrimitive::Line(orig_l), GeometryPrimitive::Line(imp_l)) => {
            assert!(orig_l.approx_eq(imp_l, &tol));
            assert!((orig_l.length().value() - imp_l.length().value()).abs() < 1e-7);
        }
        _ => panic!("Expected Line primitive"),
    }

    // Compare CIRCLE
    let orig_circ_ent = &original_model.entities()[1];
    let imp_circ_ent = &imported_model.entities()[1];
    assert_eq!(imp_circ_ent.layer(), orig_circ_ent.layer());
    assert!(imp_circ_ent.handle().is_some());
    match (&orig_circ_ent.primitive, &imp_circ_ent.primitive) {
        (GeometryPrimitive::Circle(orig_c), GeometryPrimitive::Circle(imp_c)) => {
            assert!(orig_c.approx_eq(imp_c, &tol));
            assert!((orig_c.radius.value() - imp_c.radius.value()).abs() < 1e-7);
            assert!((orig_c.area().value() - imp_c.area().value()).abs() < 1e-6);
        }
        _ => panic!("Expected Circle primitive"),
    }

    // Compare ARC
    let orig_arc_ent = &original_model.entities()[2];
    let imp_arc_ent = &imported_model.entities()[2];
    assert_eq!(imp_arc_ent.layer(), orig_arc_ent.layer());
    assert!(imp_arc_ent.handle().is_some());
    match (&orig_arc_ent.primitive, &imp_arc_ent.primitive) {
        (GeometryPrimitive::Arc(orig_a), GeometryPrimitive::Arc(imp_a)) => {
            assert!(orig_a.approx_eq(imp_a, &tol));
            assert!((orig_a.radius.value() - imp_a.radius.value()).abs() < 1e-7);
            assert!((orig_a.sweep_angle_deg() - imp_a.sweep_angle_deg()).abs() < 1e-5);
            assert!((orig_a.length().value() - imp_a.length().value()).abs() < 1e-7);
        }
        _ => panic!("Expected Arc primitive"),
    }

    // Compare composite bounding boxes
    let orig_bbox = original_model.bounding_box().unwrap();
    let imp_bbox = imported_model.bounding_box().unwrap();
    assert!((orig_bbox.width().value() - imp_bbox.width().value()).abs() < 1e-6);
    assert!((orig_bbox.height().value() - imp_bbox.height().value()).abs() < 1e-6);
}

#[test]
fn test_unknown_unit_handling() {
    // In DXF, 7 = Kilometers, 8 = Microinches, which are unsupported in DxfDrawingUnits
    let dxf_content = r#"  0
SECTION
  2
HEADER
  9
$INSUNITS
 70
     7
  0
ENDSEC
  0
SECTION
  2
ENTITIES
  0
ENDSEC
  0
EOF
"#;
    let mut cursor = std::io::Cursor::new(dxf_content.as_bytes());
    let opts = DxfImportOptions::default();
    let res = DxfReader::read_from_reader(&mut cursor, &opts);
    assert!(matches!(res, Err(DxfError::UnsupportedDrawingUnits(_))));
}

#[test]
fn test_centimeters_inches_feet_conversions() {
    // Centimeters
    let mut model_cm = GeometryModel::new();
    let line_cm = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        Point2::from_xy_meters(0.5, 0.0).unwrap(), // 50 cm
    )
    .unwrap();
    model_cm.add_entity(GeometryEntity::line(line_cm).with_layer("CM_TEST"));

    let mut buf = Vec::new();
    let export_opts = DxfExportOptions {
        units: DxfDrawingUnits::Centimeters,
        polyline_encoding: DxfPolylineEncoding::Lightweight,
    };
    DxfWriter::write_to_writer(&model_cm, &mut buf, &export_opts).expect("Export cm succeeds");

    let mut cursor = std::io::Cursor::new(buf);
    let import_opts = DxfImportOptions::default();
    let res = DxfReader::read_from_reader(&mut cursor, &import_opts).expect("Import cm succeeds");
    assert_eq!(res.units, DxfDrawingUnits::Centimeters);
    let ent = &res.model.entities()[0];
    match &ent.primitive {
        GeometryPrimitive::Line(l) => {
            assert!((l.length().value() - 0.5).abs() < 1e-7);
        }
        _ => panic!("Expected Line"),
    }

    // Inches
    let dxf_inches = r#"  0
SECTION
  2
HEADER
  9
$INSUNITS
 70
     1
  0
ENDSEC
  0
SECTION
  2
ENTITIES
  0
LINE
  8
INCHES_TEST
 10
0.0
 20
0.0
 30
0.0
 11
100.0
 21
0.0
 31
0.0
  0
ENDSEC
  0
EOF
"#;
    let mut cursor_in = std::io::Cursor::new(dxf_inches.as_bytes());
    let res_in = DxfReader::read_from_reader(&mut cursor_in, &import_opts).expect("Import inches");
    assert_eq!(res_in.units, DxfDrawingUnits::Inches);
    match &res_in.model.entities()[0].primitive {
        GeometryPrimitive::Line(l) => {
            // 100 inches = 2.54 meters
            assert!((l.length().value() - 2.54).abs() < 1e-7);
        }
        _ => panic!("Expected Line"),
    }

    // Feet
    let dxf_feet = r#"  0
SECTION
  2
HEADER
  9
$INSUNITS
 70
     2
  0
ENDSEC
  0
SECTION
  2
ENTITIES
  0
LINE
  8
FEET_TEST
 10
0.0
 20
0.0
 30
0.0
 11
10.0
 21
0.0
 31
0.0
  0
ENDSEC
  0
EOF
"#;
    let mut cursor_ft = std::io::Cursor::new(dxf_feet.as_bytes());
    let res_ft = DxfReader::read_from_reader(&mut cursor_ft, &import_opts).expect("Import feet");
    assert_eq!(res_ft.units, DxfDrawingUnits::Feet);
    match &res_ft.model.entities()[0].primitive {
        GeometryPrimitive::Line(l) => {
            // 10 feet = 3.048 meters
            assert!((l.length().value() - 3.048).abs() < 1e-7);
        }
        _ => panic!("Expected Line"),
    }
}

#[test]
fn test_round_trip_meters_export() {
    let mut model = GeometryModel::new();
    let line = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        Point2::from_xy_meters(12.0, 16.0).unwrap(),
    )
    .unwrap();
    model.add_entity(GeometryEntity::line(line).with_layer("SURVEY_BOUNDARY"));

    let temp_file = std::env::temp_dir().join(format!("cemp_m_roundtrip_{}.dxf", Uuid::new_v4()));
    let export_opts = DxfExportOptions {
        units: DxfDrawingUnits::Meters,
        polyline_encoding: DxfPolylineEncoding::Lightweight,
    };

    DxfWriter::write_to_file(&model, &temp_file, &export_opts).expect("Export succeeds");

    let import_opts = DxfImportOptions::default();
    let imported = DxfReader::read_from_file(&temp_file, &import_opts).expect("Import succeeds");
    let _ = std::fs::remove_file(&temp_file);

    assert_eq!(imported.units, DxfDrawingUnits::Meters);
    assert_eq!(imported.model.len(), 1);
    match &imported.model.entities()[0].primitive {
        GeometryPrimitive::Line(l) => {
            assert_eq!(l.length().value(), 20.0);
        }

        _ => panic!("Expected Line"),
    }
}

#[test]
fn test_polyline_round_trip_both_encodings() {
    let polyline = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.5).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 2.0).unwrap(), 0.0).unwrap(),
        ],
        true,
    )
    .unwrap();
    let mut model = GeometryModel::new();
    model.add_entity(
        GeometryEntity::polyline(polyline)
            .with_layer("BULGED")
            .with_handle("A1"),
    );

    for encoding in [
        DxfPolylineEncoding::Lightweight,
        DxfPolylineEncoding::Legacy2D,
    ] {
        let options = DxfExportOptions {
            units: DxfDrawingUnits::Meters,
            polyline_encoding: encoding,
        };
        let mut bytes = Vec::new();
        DxfWriter::write_to_writer(&model, &mut bytes, &options).unwrap();
        let imported = DxfReader::read_from_reader(
            &mut std::io::Cursor::new(bytes),
            &DxfImportOptions::default(),
        )
        .unwrap();
        assert_eq!(imported.model.len(), 1);
        assert!(imported.warnings.is_empty());
        match &imported.model.entities()[0].primitive {
            GeometryPrimitive::Polyline(polyline) => {
                assert!(polyline.is_closed());
                assert!((polyline.vertices()[0].bulge_to_next() - 0.5).abs() < 1e-12);
                assert_eq!(imported.model.entities()[0].layer(), "BULGED");
                assert_eq!(imported.model.entities()[0].handle(), Some("A1"));
                let expected_source_type = match encoding {
                    DxfPolylineEncoding::Lightweight => "LWPOLYLINE",
                    DxfPolylineEncoding::Legacy2D => "POLYLINE",
                };
                assert_eq!(
                    imported.model.entities()[0].source_type(),
                    Some(expected_source_type)
                );
            }
            _ => panic!("expected polyline"),
        }
    }
}

#[test]
fn test_dxf_unit_provenance_and_override_matrix() {
    // 1. Declared millimeters without override
    let mm_dxf = r#"  0
SECTION
  2
HEADER
  9
$INSUNITS
 70
     4
  0
ENDSEC
  0
SECTION
  2
ENTITIES
  0
LINE
  8
WALL
  5
A1
 10
0.0
 20
0.0
 30
0.0
 11
5000.0
 21
0.0
 31
0.0
  0
ENDSEC
  0
EOF"#;
    let res = DxfReader::read_from_reader(
        &mut std::io::Cursor::new(mm_dxf),
        &DxfImportOptions::default(),
    )
    .unwrap();
    assert_eq!(res.declared_units, DxfDrawingUnits::Millimeters);
    assert_eq!(res.effective_units, DxfDrawingUnits::Millimeters);
    assert_eq!(res.units, DxfDrawingUnits::Millimeters);
    assert_eq!(res.unit_override, None);
    // 5000 mm scaled by 0.001 = 5.0 meters
    let ent = &res.model.entities()[0];
    assert_eq!(ent.source_type(), Some("LINE"));
    match &ent.primitive {
        GeometryPrimitive::Line(l) => assert!((l.length().value() - 5.0).abs() < 1e-9),
        _ => panic!("Expected line"),
    }

    // 2. Declared meters without override
    let m_dxf = r#"  0
SECTION
  2
HEADER
  9
$INSUNITS
 70
     6
  0
ENDSEC
  0
SECTION
  2
ENTITIES
  0
LINE
  8
WALL
  5
B1
 10
0.0
 20
0.0
 30
0.0
 11
5.0
 21
0.0
 31
0.0
  0
ENDSEC
  0
EOF"#;
    let res = DxfReader::read_from_reader(
        &mut std::io::Cursor::new(m_dxf),
        &DxfImportOptions::default(),
    )
    .unwrap();
    assert_eq!(res.declared_units, DxfDrawingUnits::Meters);
    assert_eq!(res.effective_units, DxfDrawingUnits::Meters);
    assert_eq!(res.units, DxfDrawingUnits::Meters);
    assert_eq!(res.unit_override, None);
    match &res.model.entities()[0].primitive {
        GeometryPrimitive::Line(l) => assert!((l.length().value() - 5.0).abs() < 1e-9),
        _ => panic!("Expected line"),
    }

    // 3. Unitless drawing without override: must be rejected
    let unitless_dxf = r#"  0
SECTION
  2
HEADER
  9
$INSUNITS
 70
     0
  0
ENDSEC
  0
SECTION
  2
ENTITIES
  0
ENDSEC
  0
EOF"#;
    let err = DxfReader::read_from_reader(
        &mut std::io::Cursor::new(unitless_dxf),
        &DxfImportOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(
        err,
        cemp_dxf::DxfError::UnitlessDrawingWithoutOverride
    ));

    // 4. Unitless drawing with millimeter override
    let res = DxfReader::read_from_reader(
        &mut std::io::Cursor::new(unitless_dxf),
        &DxfImportOptions {
            unit_override: Some(DxfDrawingUnits::Millimeters),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(res.declared_units, DxfDrawingUnits::Unitless);
    assert_eq!(res.effective_units, DxfDrawingUnits::Millimeters);
    assert_eq!(res.units, DxfDrawingUnits::Millimeters);
    assert_eq!(res.unit_override, Some(DxfDrawingUnits::Millimeters));

    // 5. Declared millimeters with explicit meters override (scale changes accordingly, no double conversion)
    let res = DxfReader::read_from_reader(
        &mut std::io::Cursor::new(mm_dxf),
        &DxfImportOptions {
            unit_override: Some(DxfDrawingUnits::Meters),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(res.declared_units, DxfDrawingUnits::Millimeters);
    assert_eq!(res.effective_units, DxfDrawingUnits::Meters);
    assert_eq!(res.units, DxfDrawingUnits::Meters);
    assert_eq!(res.unit_override, Some(DxfDrawingUnits::Meters));
    // When overridden with meters, 5000 units are treated as 5000 meters (scale factor 1.0)
    match &res.model.entities()[0].primitive {
        GeometryPrimitive::Line(l) => assert!((l.length().value() - 5000.0).abs() < 1e-9),
        _ => panic!("Expected line"),
    }
}
