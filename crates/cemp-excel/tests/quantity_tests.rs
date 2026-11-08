use cemp_excel::{
    compute_source_entity_id, create_workbook, extract_geometry_measurements,
    extract_geometry_measurements_with_policy, quantity_report_table, read_quantity_report,
    table_to_worksheet_spec, write_quantity_report, CellValue, GeometryDiagnostic,
    GeometryMeasurementKind, GeometryMeasurementReport, MeasurementCompleteness, MeasurementPolicy,
    QuantityDiagnostic, QuantityInput, QuantityKind, QuantityReport, QuantitySource,
    ReconciliationIssue, SourceArtifactContext, ValidationStatus, WorkbookSpec,
};
use cemp_geometry::{
    Arc2, Circle2, GeometryEntity, GeometryModel, LineSegment2, Point2, Polyline2, PolylineVertex2,
};
use cemp_project::{Project, UnitSystemPreset};
use cemp_units::{AreaM2, EngineeringUnit, LengthMeter, QuantityValue};
use std::collections::BTreeMap;

fn project() -> Project {
    let mut project = Project::new("Takeoff", UnitSystemPreset::SiMKn);
    project.id = "CEMP-TEST".into();
    project.revision = 4;
    project
}

fn source(project: &Project, element: &str) -> Option<QuantitySource> {
    Some(QuantitySource::from_project(
        project,
        element,
        "manual-input",
    ))
}

#[test]
fn calculates_concrete_reinforcement_and_formwork_deterministically() {
    let project = project();
    let report = QuantityReport::from_project(
        &project,
        &[
            QuantityInput::Concrete {
                element_id: "C-01".into(),
                length: LengthMeter::new(5.0),
                width: LengthMeter::new(2.0),
                thickness: LengthMeter::new(0.3),
                source: source(&project, "C-01"),
            },
            QuantityInput::Reinforcement {
                element_id: "R-01".into(),
                bar_length: LengthMeter::new(6.0),
                bar_count: 10,
                mass_per_length_kg: 2.466,
                source: source(&project, "R-01"),
            },
            QuantityInput::Formwork {
                element_id: "F-01".into(),
                length: LengthMeter::new(5.0),
                width: LengthMeter::new(0.3),
                source: source(&project, "F-01"),
            },
        ],
    )
    .unwrap();

    assert_eq!(
        report
            .rows
            .iter()
            .find(|row| row.quantity_type == QuantityKind::ConcreteVolume)
            .unwrap()
            .quantity
            .value(),
        3.0
    );
    assert_eq!(
        report
            .rows
            .iter()
            .find(|row| row.quantity_type == QuantityKind::ReinforcementMass)
            .unwrap()
            .quantity
            .value(),
        147.96
    );
    assert_eq!(
        report
            .rows
            .iter()
            .find(|row| row.quantity_type == QuantityKind::FormworkArea)
            .unwrap()
            .quantity
            .value(),
        1.5
    );
    assert!(report
        .rows
        .iter()
        .all(|row| row.validation == ValidationStatus::Valid));
}

#[test]
fn detects_invalid_missing_and_stale_sources() {
    let project = project();
    let invalid = QuantityReport::from_project(
        &project,
        &[QuantityInput::Formwork {
            element_id: "F-INVALID".into(),
            length: LengthMeter::new(-1.0),
            width: LengthMeter::new(2.0),
            source: source(&project, "F-INVALID"),
        }],
    )
    .unwrap_err();
    assert!(matches!(invalid, QuantityDiagnostic::InvalidInput { .. }));

    let missing = QuantityReport::from_project(
        &project,
        &[QuantityInput::Formwork {
            element_id: "F-MISSING".into(),
            length: LengthMeter::new(1.0),
            width: LengthMeter::new(2.0),
            source: None,
        }],
    )
    .unwrap_err();
    assert!(matches!(missing, QuantityDiagnostic::MissingSource { .. }));

    let mut stale = project.clone();
    stale.revision = 3;
    let stale_error = QuantityReport::from_project(
        &project,
        &[QuantityInput::Formwork {
            element_id: "F-STALE".into(),
            length: LengthMeter::new(1.0),
            width: LengthMeter::new(2.0),
            source: source(&stale, "F-STALE"),
        }],
    )
    .unwrap_err();
    assert!(matches!(
        stale_error,
        QuantityDiagnostic::StaleRevision { .. }
    ));

    let mismatched_source = QuantityReport::from_project(
        &project,
        &[QuantityInput::Formwork {
            element_id: "F-EXPECTED".into(),
            length: LengthMeter::new(1.0),
            width: LengthMeter::new(2.0),
            source: source(&project, "F-OTHER"),
        }],
    )
    .unwrap_err();
    assert!(matches!(
        mismatched_source,
        QuantityDiagnostic::InvalidInput { .. }
    ));
}

#[test]
fn aggregates_and_reconciles_totals() {
    let project = project();
    let report = QuantityReport::from_project(
        &project,
        &[
            QuantityInput::Formwork {
                element_id: "F-01".into(),
                length: LengthMeter::new(2.0),
                width: LengthMeter::new(3.0),
                source: source(&project, "F-01"),
            },
            QuantityInput::Formwork {
                element_id: "F-02".into(),
                length: LengthMeter::new(1.0),
                width: LengthMeter::new(3.0),
                source: source(&project, "F-02"),
            },
        ],
    )
    .unwrap();
    let mut expected = BTreeMap::new();
    expected.insert(
        QuantityKind::FormworkArea,
        QuantityValue::new(9.0, EngineeringUnit::M2).unwrap(),
    );
    assert!(report.reconcile(&expected).is_consistent);
    let missing = report.reconcile(&BTreeMap::new());
    assert!(!missing.is_consistent);
    assert!(missing.diagnostics.iter().any(|diagnostic| {
        diagnostic.issue == cemp_excel::ReconciliationIssue::MissingIndependentTotal
    }));
    expected.insert(
        QuantityKind::FormworkArea,
        QuantityValue::new(8.0, EngineeringUnit::M2).unwrap(),
    );
    assert!(!report.reconcile(&expected).is_consistent);

    expected.insert(
        QuantityKind::FormworkArea,
        QuantityValue::new(9.0, EngineeringUnit::M3).unwrap(),
    );
    let unit_mismatch = report.reconcile(&expected);
    assert!(!unit_mismatch.is_consistent);
    assert!(unit_mismatch.diagnostics.iter().any(|diagnostic| {
        diagnostic.issue == cemp_excel::ReconciliationIssue::IncompatibleUnit
    }));

    expected.insert(
        QuantityKind::FormworkArea,
        QuantityValue::new(9.0 + 5e-10, EngineeringUnit::M2).unwrap(),
    );
    assert!(report.reconcile(&expected).is_consistent);

    assert!(QuantityValue::new(f64::NAN, EngineeringUnit::M2).is_err());
    assert!(QuantityValue::new(f64::INFINITY, EngineeringUnit::M2).is_err());
}

#[test]
fn rejects_checked_arithmetic_overflow() {
    let project = project();
    let error = QuantityReport::from_project(
        &project,
        &[QuantityInput::Concrete {
            element_id: "C-OVERFLOW".into(),
            length: LengthMeter::new(f64::MAX),
            width: LengthMeter::new(2.0),
            thickness: LengthMeter::new(1.0),
            source: source(&project, "C-OVERFLOW"),
        }],
    )
    .unwrap_err();
    assert!(matches!(error, QuantityDiagnostic::Arithmetic { .. }));
}

#[test]
fn extracts_supported_geometry_and_reports_missing_source() {
    let project = project();
    let line = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        Point2::from_xy_meters(3.0, 0.0).unwrap(),
    )
    .unwrap();
    let mut model = GeometryModel::new();
    model.add_entity(GeometryEntity::line(line).with_handle("E-01"));
    let measurements = extract_geometry_measurements(&model, &project).unwrap();
    assert_eq!(measurements[0].value.value(), 3.0);

    model.add_entity(GeometryEntity::line(line));
    let diagnostics = extract_geometry_measurements(&model, &project).unwrap_err();
    assert!(diagnostics
        .iter()
        .any(|diagnostic| matches!(diagnostic, GeometryDiagnostic::MissingSource { .. })));
}

#[test]
fn creates_deterministic_excel_report_and_reads_it_back() {
    let project = project();
    let inputs = [QuantityInput::Formwork {
        element_id: "F-01".into(),
        length: LengthMeter::new(2.0),
        width: LengthMeter::new(3.0),
        source: source(&project, "F-01"),
    }];
    let first = QuantityReport::from_project(&project, &inputs).unwrap();
    let second = QuantityReport::from_project(&project, &inputs).unwrap();
    assert_eq!(first, second);

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("quantities.xlsx");
    let readback = write_quantity_report(&path, &first).unwrap();
    assert_eq!(readback, first);
}

#[test]
fn rejects_tampered_excel_unit_provenance_and_rows() {
    let project = project();
    let report = QuantityReport::from_project(
        &project,
        &[QuantityInput::Formwork {
            element_id: "F-01".into(),
            length: LengthMeter::new(2.0),
            width: LengthMeter::new(3.0),
            source: source(&project, "F-01"),
        }],
    )
    .unwrap();
    let directory = tempfile::tempdir().unwrap();

    let mut unit_spec = table_to_worksheet_spec(&quantity_report_table(&report)).unwrap();
    unit_spec.rows[2][5] = CellValue::Text("m³".into());
    let unit_path = directory.path().join("wrong-unit.xlsx");
    create_workbook(
        &unit_path,
        &WorkbookSpec {
            worksheets: vec![unit_spec],
        },
    )
    .unwrap();
    assert!(read_quantity_report(&unit_path, &report).is_err());

    let mut provenance_spec = table_to_worksheet_spec(&quantity_report_table(&report)).unwrap();
    provenance_spec.rows[0][1] = CellValue::Text(
        r#"{"id":"quantity-takeoff","name":"Quantity Takeoff Report","worksheet":"Quantities","provenance":{"project_id":"OTHER","project_revision":4},"sources":{}}"#.into(),
    );
    let provenance_path = directory.path().join("wrong-provenance.xlsx");
    create_workbook(
        &provenance_path,
        &WorkbookSpec {
            worksheets: vec![provenance_spec],
        },
    )
    .unwrap();
    assert!(read_quantity_report(&provenance_path, &report).is_err());

    let mut rows_spec = table_to_worksheet_spec(&quantity_report_table(&report)).unwrap();
    rows_spec.rows.pop();
    let rows_path = directory.path().join("missing-row.xlsx");
    create_workbook(
        &rows_path,
        &WorkbookSpec {
            worksheets: vec![rows_spec],
        },
    )
    .unwrap();
    assert!(read_quantity_report(&rows_path, &report).is_err());
}

#[test]
fn test_geometry_measurement_policy_permissive_strict_and_completeness() {
    let project = project();
    let mut model = GeometryModel::new();

    // 1. Line (handle L1): length 5.0m
    let line = LineSegment2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        Point2::from_xy_meters(5.0, 0.0).unwrap(),
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::line(line)
            .with_handle("L1")
            .with_layer("BEAMS")
            .with_source_type("LINE"),
    );

    // 2. Arc (handle A1): quarter-circle radius 2.0m, length = pi m
    let arc = Arc2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        LengthMeter::new(2.0),
        0.0,
        std::f64::consts::FRAC_PI_2,
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::arc(arc)
            .with_handle("A1")
            .with_layer("CURBS")
            .with_source_type("ARC"),
    );

    // 3. Circle (handle C1): radius 1.0m, area = pi m², circ = 2*pi m
    let circle = Circle2::new(
        Point2::from_xy_meters(0.0, 0.0).unwrap(),
        LengthMeter::new(1.0),
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::circle(circle)
            .with_handle("C1")
            .with_layer("COLUMNS")
            .with_source_type("CIRCLE"),
    );

    // 4. Closed polyline (handle P_CLOSED): 2x2 square, perim = 8.0m, area = 4.0m²
    let closed_poly = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 2.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 2.0).unwrap(), 0.0).unwrap(),
        ],
        true,
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::polyline(closed_poly)
            .with_handle("P_CLOSED")
            .with_layer("SLABS")
            .with_source_type("LWPOLYLINE"),
    );

    // 5. Open polyline (handle P_OPEN): 2 segments length = 3.0 + 4.0 = 7.0m
    let open_poly = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(3.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(3.0, 4.0).unwrap(), 0.0).unwrap(),
        ],
        false,
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::polyline(open_poly)
            .with_handle("P_OPEN")
            .with_layer("WALLS")
            .with_source_type("POLYLINE"),
    );

    // 6. Self-intersecting bowtie closed polyline (handle P_BOWTIE): perimeter valid, area invalid
    let bowtie_poly = Polyline2::new(
        vec![
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 2.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(2.0, 0.0).unwrap(), 0.0).unwrap(),
            PolylineVertex2::new(Point2::from_xy_meters(0.0, 2.0).unwrap(), 0.0).unwrap(),
        ],
        true,
    )
    .unwrap();
    model.add_entity(
        GeometryEntity::polyline(bowtie_poly)
            .with_handle("P_BOWTIE")
            .with_layer("MISC")
            .with_source_type("LWPOLYLINE"),
    );

    // 7. Entity missing handle: completely unmeasurable/excluded
    let no_handle_line = LineSegment2::new(
        Point2::from_xy_meters(10.0, 10.0).unwrap(),
        Point2::from_xy_meters(12.0, 10.0).unwrap(),
    )
    .unwrap();
    model.add_entity(GeometryEntity::line(no_handle_line).with_layer("TEMP"));

    // Context for artifact provenance
    let artifact_context = SourceArtifactContext {
        artifact_path: Some("drawings/test.dxf".into()),
        artifact_sha256: Some("sha256_dummy_hash".into()),
        source_format: Some("DXF".into()),
        declared_units: Some("Millimeters".into()),
        effective_units: Some("Meters".into()),
        unit_override: Some("Meters".into()),
    };

    // Strict mode MUST fail because there are diagnostics (missing handle and bowtie area)
    let strict_err = extract_geometry_measurements_with_policy(
        &model,
        &project,
        Some(&artifact_context),
        MeasurementPolicy::Strict,
    )
    .unwrap_err();
    assert!(!strict_err.is_empty());

    // Permissive mode MUST succeed and return structured report
    let rep: GeometryMeasurementReport = extract_geometry_measurements_with_policy(
        &model,
        &project,
        Some(&artifact_context),
        MeasurementPolicy::Permissive,
    )
    .unwrap();

    assert_eq!(rep.total_entity_count, 7);
    assert_eq!(rep.measured_entity_count, 6); // L1, A1, C1, P_CLOSED, P_OPEN, P_BOWTIE
    assert_eq!(rep.excluded_entity_count, 1); // unhandled line
                                              // Measurements:
                                              // L1: 1 (length)
                                              // A1: 1 (length)
                                              // C1: 2 (area, circ)
                                              // P_CLOSED: 2 (perimeter, area)
                                              // P_OPEN: 1 (length)
                                              // P_BOWTIE: 1 (perimeter)
                                              // Total = 1 + 1 + 2 + 2 + 1 + 1 = 8
    assert_eq!(rep.measurement_count, 8);
    assert_eq!(
        rep.completeness,
        MeasurementCompleteness::PartialWithDiagnostics
    );
    assert_eq!(rep.diagnostics.len(), 2); // 1 missing source + 1 bowtie area error

    // Verify composite element IDs and provenance
    let expected_l1_id = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&artifact_context),
        "BEAMS",
        "L1",
        Some("LINE"),
    );
    let l1_m = rep
        .measurements
        .iter()
        .find(|m| m.source.entity_handle.as_deref() == Some("L1"))
        .unwrap();
    assert_eq!(l1_m.element_id, expected_l1_id);
    assert_eq!(l1_m.kind, GeometryMeasurementKind::Length);
    assert_eq!(l1_m.value.value(), 5.0);
    assert_eq!(l1_m.source.entity_handle.as_deref(), Some("L1"));
    assert_eq!(l1_m.source.layer.as_deref(), Some("BEAMS"));
    assert_eq!(l1_m.source.source_entity_type.as_deref(), Some("LINE"));
    assert_eq!(
        l1_m.source
            .artifact
            .as_ref()
            .unwrap()
            .declared_units
            .as_deref(),
        Some("Millimeters")
    );

    let c1_area = rep
        .measurements
        .iter()
        .find(|m| {
            m.source.entity_handle.as_deref() == Some("C1")
                && m.kind == GeometryMeasurementKind::Area
        })
        .unwrap();
    assert!((c1_area.value.value() - std::f64::consts::PI).abs() < 1e-9);

    let c1_circ = rep
        .measurements
        .iter()
        .find(|m| {
            m.source.entity_handle.as_deref() == Some("C1")
                && m.kind == GeometryMeasurementKind::Circumference
        })
        .unwrap();
    assert!((c1_circ.value.value() - 2.0 * std::f64::consts::PI).abs() < 1e-9);

    let p_perim = rep
        .measurements
        .iter()
        .find(|m| {
            m.source.entity_handle.as_deref() == Some("P_CLOSED")
                && m.kind == GeometryMeasurementKind::Perimeter
        })
        .unwrap();
    assert_eq!(p_perim.value.value(), 8.0);

    let p_area = rep
        .measurements
        .iter()
        .find(|m| {
            m.source.entity_handle.as_deref() == Some("P_CLOSED")
                && m.kind == GeometryMeasurementKind::Area
        })
        .unwrap();
    assert_eq!(p_area.value.value(), 4.0);

    // Test fully complete model
    let mut clean_model = GeometryModel::new();
    clean_model.add_entity(
        GeometryEntity::line(line)
            .with_handle("L1")
            .with_layer("BEAMS"),
    );
    let clean_rep = extract_geometry_measurements_with_policy(
        &clean_model,
        &project,
        None,
        MeasurementPolicy::Permissive,
    )
    .unwrap();
    assert_eq!(clean_rep.completeness, MeasurementCompleteness::Complete);
    assert_eq!(clean_rep.excluded_entity_count, 0);

    // Test completely failed model (all entities missing handle)
    let mut failed_model = GeometryModel::new();
    failed_model.add_entity(GeometryEntity::line(line));
    let failed_rep = extract_geometry_measurements_with_policy(
        &failed_model,
        &project,
        None,
        MeasurementPolicy::Permissive,
    )
    .unwrap();
    assert_eq!(failed_rep.completeness, MeasurementCompleteness::Failed);
    assert_eq!(failed_rep.measured_entity_count, 0);
    assert_eq!(failed_rep.excluded_entity_count, 1);
}

#[test]
fn test_concrete_area_thickness_and_direct_geometry_calculations() {
    let project = project();

    // 1. Valid ConcreteAreaThickness: 25.0 m² area × 0.2 m thickness = 5.0 m³ volume
    let inputs = [
        QuantityInput::ConcreteAreaThickness {
            element_id: "SLAB-01".into(),
            area: AreaM2::new(25.0),
            thickness: LengthMeter::new(0.2),
            source: source(&project, "SLAB-01"),
        },
        QuantityInput::DirectGeometry {
            element_id: "LINE-01".into(),
            quantity_type: QuantityKind::GeometricLength,
            value: QuantityValue::new(12.5, EngineeringUnit::M).unwrap(),
            source: source(&project, "LINE-01"),
        },
        QuantityInput::DirectGeometry {
            element_id: "PERIM-01".into(),
            quantity_type: QuantityKind::PerimeterLength,
            value: QuantityValue::new(20.0, EngineeringUnit::M).unwrap(),
            source: source(&project, "PERIM-01"),
        },
        QuantityInput::DirectGeometry {
            element_id: "CIRC-01".into(),
            quantity_type: QuantityKind::CircumferenceLength,
            value: QuantityValue::new(std::f64::consts::TAU, EngineeringUnit::M).unwrap(),
            source: source(&project, "CIRC-01"),
        },
        QuantityInput::DirectGeometry {
            element_id: "AREA-01".into(),
            quantity_type: QuantityKind::GeometricArea,
            value: QuantityValue::new(50.0, EngineeringUnit::M2).unwrap(),
            source: source(&project, "AREA-01"),
        },
    ];

    let report = QuantityReport::from_project(&project, &inputs).unwrap();
    assert_eq!(report.rows.len(), 5);

    let slab_row = report
        .rows
        .iter()
        .find(|r| r.element_id == "SLAB-01")
        .unwrap();
    assert_eq!(slab_row.quantity_type, QuantityKind::ConcreteVolume);
    assert_eq!(slab_row.quantity.value(), 5.0);
    assert_eq!(slab_row.quantity.unit(), EngineeringUnit::M3);
    assert_eq!(slab_row.formula, "area × thickness");
    assert_eq!(slab_row.inputs[0].name, "area");
    assert_eq!(slab_row.inputs[0].value, "25");
    assert_eq!(slab_row.inputs[1].name, "thickness");
    assert_eq!(slab_row.inputs[1].value, "0.2");

    let perim_row = report
        .rows
        .iter()
        .find(|r| r.element_id == "PERIM-01")
        .unwrap();
    assert_eq!(perim_row.quantity_type, QuantityKind::PerimeterLength);
    assert_eq!(perim_row.quantity.value(), 20.0);
    assert_eq!(perim_row.quantity.unit(), EngineeringUnit::M);

    // 2. Reject negative or non-finite inputs
    let invalid_area = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(-5.0),
            thickness: LengthMeter::new(0.2),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        invalid_area,
        Err(QuantityDiagnostic::InvalidInput { .. })
    ));

    let invalid_thickness = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(10.0),
            thickness: LengthMeter::new(-0.2),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        invalid_thickness,
        Err(QuantityDiagnostic::InvalidInput { .. })
    ));

    let overflow = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(f64::MAX),
            thickness: LengthMeter::new(2.0),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        overflow,
        Err(QuantityDiagnostic::Arithmetic { .. })
    ));

    // Incompatible unit for DirectGeometry
    let unit_mismatch = QuantityReport::from_project(
        &project,
        &[QuantityInput::DirectGeometry {
            element_id: "ERR".into(),
            quantity_type: QuantityKind::GeometricLength,
            value: QuantityValue::new(10.0, EngineeringUnit::M2).unwrap(),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        unit_mismatch,
        Err(QuantityDiagnostic::InvalidInput { .. })
    ));

    // 3. Reconcile all kinds
    let mut independent = BTreeMap::new();
    independent.insert(
        QuantityKind::ConcreteVolume,
        QuantityValue::new(5.0, EngineeringUnit::M3).unwrap(),
    );
    independent.insert(
        QuantityKind::GeometricLength,
        QuantityValue::new(12.5, EngineeringUnit::M).unwrap(),
    );
    independent.insert(
        QuantityKind::PerimeterLength,
        QuantityValue::new(20.0, EngineeringUnit::M).unwrap(),
    );
    independent.insert(
        QuantityKind::CircumferenceLength,
        QuantityValue::new(std::f64::consts::TAU, EngineeringUnit::M).unwrap(),
    );
    independent.insert(
        QuantityKind::GeometricArea,
        QuantityValue::new(50.0, EngineeringUnit::M2).unwrap(),
    );

    let recon = report.reconcile(&independent);
    assert!(recon.is_consistent);
    assert!(recon.diagnostics.is_empty());
}

#[test]
fn test_structured_provenance_backward_compatibility_and_round_trip() {
    let project = project();

    // 1. Verify older legacy JSON deserialization without new optional fields
    let legacy_json = r#"{
        "project_id": "CEMP-TEST",
        "project_revision": 4,
        "element_id": "E-LEGACY",
        "source": "manual-input"
    }"#;
    let legacy_source: QuantitySource = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(legacy_source.project_id, "CEMP-TEST");
    assert_eq!(legacy_source.project_revision, 4);
    assert_eq!(legacy_source.element_id, "E-LEGACY");
    assert_eq!(legacy_source.source, "manual-input");
    assert!(legacy_source.artifact.is_none());
    assert!(legacy_source.entity_handle.is_none());
    assert!(legacy_source.layer.is_none());
    assert!(legacy_source.source_entity_type.is_none());

    // 2. Structured source with full artifact context
    let full_source =
        QuantitySource::from_project(&project, "drawings/found.dxf:SLABS:3F", "DXF:3F")
            .with_artifact_context(
                Some(SourceArtifactContext {
                    artifact_path: Some("drawings/found.dxf".into()),
                    artifact_sha256: Some(
                        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".into(),
                    ),
                    source_format: Some("DXF".into()),
                    declared_units: Some("Millimeters".into()),
                    effective_units: Some("Meters".into()),
                    unit_override: Some("Meters".into()),
                }),
                Some("3F".into()),
                Some("SLABS".into()),
                Some("LWPOLYLINE".into()),
            );

    let serialized = serde_json::to_string(&full_source).unwrap();
    let deserialized: QuantitySource = serde_json::from_str(&serialized).unwrap();
    assert_eq!(deserialized, full_source);
    assert_eq!(deserialized.entity_handle.as_deref(), Some("3F"));
    assert_eq!(deserialized.layer.as_deref(), Some("SLABS"));
    assert_eq!(
        deserialized.source_entity_type.as_deref(),
        Some("LWPOLYLINE")
    );

    // 3. Round-trip report to Excel and back verifying semantic equality
    let report = QuantityReport::from_project(
        &project,
        &[
            QuantityInput::ConcreteAreaThickness {
                element_id: "drawings/found.dxf:SLABS:3F".into(),
                area: AreaM2::new(30.0),
                thickness: LengthMeter::new(0.3),
                source: Some(full_source.clone()),
            },
            QuantityInput::DirectGeometry {
                element_id: "drawings/found.dxf:SLABS:3F".into(),
                quantity_type: QuantityKind::PerimeterLength,
                value: QuantityValue::new(22.0, EngineeringUnit::M).unwrap(),
                source: Some(full_source),
            },
        ],
    )
    .unwrap();

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("full_quantities.xlsx");
    let readback = write_quantity_report(&path, &report).unwrap();
    assert_eq!(readback, report);
}

#[test]
fn test_direct_geometry_forbidden_categories_and_allowed_kinds() {
    let project = project();

    // 1. Negative tests: DirectGeometry must reject forbidden categories
    let forbidden_cases = [
        (
            QuantityKind::ConcreteVolume,
            QuantityValue::new(5.0, EngineeringUnit::M3).unwrap(),
        ),
        (
            QuantityKind::ReinforcementMass,
            QuantityValue::new(100.0, EngineeringUnit::Kg).unwrap(),
        ),
        (
            QuantityKind::FormworkArea,
            QuantityValue::new(20.0, EngineeringUnit::M2).unwrap(),
        ),
    ];

    for (kind, val) in forbidden_cases {
        let res = QuantityReport::from_project(
            &project,
            &[QuantityInput::DirectGeometry {
                element_id: "ERR".into(),
                quantity_type: kind,
                value: val.clone(),
                source: source(&project, "ERR"),
            }],
        );
        match res {
            Err(QuantityDiagnostic::InvalidInput { message, .. }) => {
                assert!(
                    message.contains("direct geometry input only supports"),
                    "Expected forbidden message, got: {message}"
                );
            }
            other => panic!("Expected InvalidInput for kind {kind:?}, got: {other:?}"),
        }
    }

    // 2. Positive tests: DirectGeometry must accept all four supported geometry kinds
    let allowed_cases = [
        (
            "LINE-01",
            QuantityKind::GeometricLength,
            QuantityValue::new(15.0, EngineeringUnit::M).unwrap(),
        ),
        (
            "AREA-01",
            QuantityKind::GeometricArea,
            QuantityValue::new(45.0, EngineeringUnit::M2).unwrap(),
        ),
        (
            "PERIM-01",
            QuantityKind::PerimeterLength,
            QuantityValue::new(30.0, EngineeringUnit::M).unwrap(),
        ),
        (
            "CIRC-01",
            QuantityKind::CircumferenceLength,
            QuantityValue::new(12.56, EngineeringUnit::M).unwrap(),
        ),
    ];

    for (id, kind, val) in allowed_cases {
        let rep = QuantityReport::from_project(
            &project,
            &[QuantityInput::DirectGeometry {
                element_id: id.into(),
                quantity_type: kind,
                value: val.clone(),
                source: source(&project, id),
            }],
        )
        .unwrap();
        assert_eq!(rep.rows.len(), 1);
        assert_eq!(rep.rows[0].element_id, id);
        assert_eq!(rep.rows[0].quantity_type, kind);
        assert_eq!(rep.rows[0].quantity, val);
        assert_eq!(rep.rows[0].formula, format!("direct_{}", kind.label()));
    }
}

#[test]
fn test_concrete_area_thickness_strict_boundary_validation() {
    let project = project();

    // 1. Zero area: must be strictly positive
    let zero_area = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(0.0),
            thickness: LengthMeter::new(0.2),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        zero_area,
        Err(QuantityDiagnostic::InvalidInput { ref message, .. }) if message.contains("strictly positive")
    ));

    // 2. Negative area
    let neg_area = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(-1.0),
            thickness: LengthMeter::new(0.2),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        neg_area,
        Err(QuantityDiagnostic::InvalidInput { ref message, .. }) if message.contains("strictly positive")
    ));

    // 3. NaN area
    let nan_area = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(f64::NAN),
            thickness: LengthMeter::new(0.2),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        nan_area,
        Err(QuantityDiagnostic::InvalidInput { ref message, .. }) if message.contains("strictly positive")
    ));

    // 4. Infinity area
    let inf_area = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(f64::INFINITY),
            thickness: LengthMeter::new(0.2),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        inf_area,
        Err(QuantityDiagnostic::InvalidInput { ref message, .. }) if message.contains("strictly positive")
    ));

    // 5. Zero thickness: must be strictly positive
    let zero_thickness = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(10.0),
            thickness: LengthMeter::new(0.0),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        zero_thickness,
        Err(QuantityDiagnostic::InvalidInput { ref message, .. }) if message.contains("strictly positive")
    ));

    // 6. Negative thickness
    let neg_thickness = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(10.0),
            thickness: LengthMeter::new(-0.2),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        neg_thickness,
        Err(QuantityDiagnostic::InvalidInput { ref message, .. }) if message.contains("strictly positive")
    ));

    // 7. NaN thickness
    let nan_thickness = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(10.0),
            thickness: LengthMeter::new(f64::NAN),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        nan_thickness,
        Err(QuantityDiagnostic::InvalidInput { ref message, .. }) if message.contains("strictly positive")
    ));

    // 8. Infinity thickness
    let inf_thickness = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(10.0),
            thickness: LengthMeter::new(f64::INFINITY),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        inf_thickness,
        Err(QuantityDiagnostic::InvalidInput { ref message, .. }) if message.contains("strictly positive")
    ));

    // 9. Overflow arithmetic
    let overflow = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "ERR".into(),
            area: AreaM2::new(f64::MAX),
            thickness: LengthMeter::new(2.0),
            source: source(&project, "ERR"),
        }],
    );
    assert!(matches!(
        overflow,
        Err(QuantityDiagnostic::Arithmetic { .. })
    ));

    // 10. Valid positive calculation
    let valid = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "OK".into(),
            area: AreaM2::new(12.5),
            thickness: LengthMeter::new(0.2),
            source: source(&project, "OK"),
        }],
    )
    .unwrap();
    assert_eq!(valid.rows[0].quantity.value(), 2.5);
    assert_eq!(valid.rows[0].quantity.unit(), EngineeringUnit::M3);
}

#[test]
fn test_collision_resistant_source_entity_identity() {
    let project = project();

    // 1. Paths/layers containing colons and other separators do not collide
    let ctx1 = SourceArtifactContext {
        artifact_path: Some("path:part1".into()),
        artifact_sha256: Some("sha_sample".into()),
        source_format: Some("DXF".into()),
        declared_units: None,
        effective_units: None,
        unit_override: None,
    };
    let ctx2 = SourceArtifactContext {
        artifact_path: Some("path".into()),
        artifact_sha256: Some("sha_sample".into()),
        source_format: Some("DXF".into()),
        declared_units: None,
        effective_units: None,
        unit_override: None,
    };

    let id1 = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&ctx1),
        "part2:layer",
        "h1",
        Some("LINE"),
    );
    let id2 = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&ctx2),
        "part1:part2:layer",
        "h1",
        Some("LINE"),
    );
    assert_ne!(
        id1, id2,
        "Separators across path/layer boundaries must not cause ID collision"
    );

    // 2. Missing artifact paths with different artifact SHA-256 values
    let ctx_sha1 = SourceArtifactContext {
        artifact_path: None,
        artifact_sha256: Some("sha_draw_1".into()),
        source_format: Some("DXF".into()),
        declared_units: None,
        effective_units: None,
        unit_override: None,
    };
    let ctx_sha2 = SourceArtifactContext {
        artifact_path: None,
        artifact_sha256: Some("sha_draw_2".into()),
        source_format: Some("DXF".into()),
        declared_units: None,
        effective_units: None,
        unit_override: None,
    };

    let id_sha1 = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&ctx_sha1),
        "WALLS",
        "10",
        Some("LINE"),
    );
    let id_sha2 = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&ctx_sha2),
        "WALLS",
        "10",
        Some("LINE"),
    );
    assert_ne!(
        id_sha1, id_sha2,
        "Different drawings without paths must not collide when handles match"
    );

    // 3. Identical handles in different source artifacts
    let ctx_art1 = SourceArtifactContext {
        artifact_path: Some("plan_A.dxf".into()),
        artifact_sha256: Some("sha1".into()),
        source_format: Some("DXF".into()),
        declared_units: None,
        effective_units: None,
        unit_override: None,
    };
    let ctx_art2 = SourceArtifactContext {
        artifact_path: Some("plan_B.dxf".into()),
        artifact_sha256: Some("sha2".into()),
        source_format: Some("DXF".into()),
        declared_units: None,
        effective_units: None,
        unit_override: None,
    };

    let id_art1 = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&ctx_art1),
        "WALLS",
        "10",
        Some("LINE"),
    );
    let id_art2 = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&ctx_art2),
        "WALLS",
        "10",
        Some("LINE"),
    );
    assert_ne!(
        id_art1, id_art2,
        "Identical handles in different files must have distinct IDs"
    );

    // 4. Deterministic output across repeated calls
    let run1 = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&ctx_art1),
        "WALLS",
        "10",
        Some("LINE"),
    );
    let run2 = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&ctx_art1),
        "WALLS",
        "10",
        Some("LINE"),
    );
    assert_eq!(
        run1, run2,
        "IDs must be strictly deterministic across calls"
    );
    assert!(run1.starts_with("entity:"));
    assert_eq!(run1.len(), "entity:".len() + 64); // "entity:" prefix + 64 hex chars

    // 5. Source entity type discrimination
    let id_line = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&ctx_art1),
        "WALLS",
        "10",
        Some("LINE"),
    );
    let id_arc = compute_source_entity_id(
        &project.id,
        project.revision,
        Some(&ctx_art1),
        "WALLS",
        "10",
        Some("ARC"),
    );
    assert_ne!(
        id_line, id_arc,
        "Entities differing only by source type must have distinct IDs"
    );

    // 6. Project revision discrimination
    let id_rev4 =
        compute_source_entity_id(&project.id, 4, Some(&ctx_art1), "WALLS", "10", Some("LINE"));
    let id_rev5 =
        compute_source_entity_id(&project.id, 5, Some(&ctx_art1), "WALLS", "10", Some("LINE"));
    assert_ne!(
        id_rev4, id_rev5,
        "Entities in different project revisions must have distinct IDs"
    );
}

#[test]
fn test_reconciliation_semantics_missing_independent_totals_and_all_kinds() {
    let project = project();

    // 1. When calculated total is zero and independent total is missing:
    // Report only has ConcreteVolume (5.0 m³).
    // The other 6 kinds have 0.0 calculated total.
    let report = QuantityReport::from_project(
        &project,
        &[QuantityInput::ConcreteAreaThickness {
            element_id: "C1".into(),
            area: AreaM2::new(25.0),
            thickness: LengthMeter::new(0.2),
            source: source(&project, "C1"),
        }],
    )
    .unwrap();

    // Provide independent total ONLY for ConcreteVolume.
    // The other 6 kinds are missing from `independent`.
    let mut independent = BTreeMap::new();
    independent.insert(
        QuantityKind::ConcreteVolume,
        QuantityValue::new(5.0, EngineeringUnit::M3).unwrap(),
    );

    let recon = report.reconcile(&independent);
    assert!(
        recon.is_consistent,
        "Missing independent totals for zero calculated quantities must be consistent"
    );
    assert!(recon.diagnostics.is_empty());

    // 2. When calculated total is non-zero and independent total is missing:
    // Clear `independent` so that ConcreteVolume (5.0 m³) has no independent entry.
    independent.clear();
    let recon_missing = report.reconcile(&independent);
    assert!(
        !recon_missing.is_consistent,
        "Missing independent total for non-zero calculated quantity must fail consistency"
    );
    assert_eq!(recon_missing.diagnostics.len(), 1);
    assert_eq!(
        recon_missing.diagnostics[0].issue,
        ReconciliationIssue::MissingIndependentTotal
    );
    assert_eq!(
        recon_missing.diagnostics[0].quantity_type,
        QuantityKind::ConcreteVolume
    );
    assert_eq!(
        recon_missing.diagnostics[0].expected,
        "missing (interpreted as zero)"
    );
    assert_eq!(recon_missing.diagnostics[0].actual, "5");

    // 3. When independent total has incompatible unit:
    let mut bad_unit_map = BTreeMap::new();
    bad_unit_map.insert(
        QuantityKind::ConcreteVolume,
        QuantityValue::new(5.0, EngineeringUnit::M2).unwrap(), // M2 instead of M3
    );
    let recon_bad_unit = report.reconcile(&bad_unit_map);
    assert!(!recon_bad_unit.is_consistent);
    assert_eq!(
        recon_bad_unit.diagnostics[0].issue,
        ReconciliationIssue::IncompatibleUnit
    );

    // 4. When independent total has value mismatch:
    let mut mismatch_map = BTreeMap::new();
    mismatch_map.insert(
        QuantityKind::ConcreteVolume,
        QuantityValue::new(10.0, EngineeringUnit::M3).unwrap(),
    );
    let recon_mismatch = report.reconcile(&mismatch_map);
    assert!(!recon_mismatch.is_consistent);
    assert_eq!(
        recon_mismatch.diagnostics[0].issue,
        ReconciliationIssue::Mismatch
    );

    // 5. Verify all seven quantity kinds can be reconciled simultaneously
    let all_kinds_report = QuantityReport::from_project(
        &project,
        &[
            QuantityInput::ConcreteAreaThickness {
                element_id: "K1".into(),
                area: AreaM2::new(10.0),
                thickness: LengthMeter::new(0.5),
                source: source(&project, "K1"),
            },
            QuantityInput::Reinforcement {
                element_id: "K2".into(),
                bar_length: LengthMeter::new(2.0),
                bar_count: 5,
                mass_per_length_kg: 2.0,
                source: source(&project, "K2"),
            },
            QuantityInput::Formwork {
                element_id: "K3".into(),
                length: LengthMeter::new(3.0),
                width: LengthMeter::new(4.0),
                source: source(&project, "K3"),
            },
            QuantityInput::DirectGeometry {
                element_id: "K4".into(),
                quantity_type: QuantityKind::GeometricLength,
                value: QuantityValue::new(7.0, EngineeringUnit::M).unwrap(),
                source: source(&project, "K4"),
            },
            QuantityInput::DirectGeometry {
                element_id: "K5".into(),
                quantity_type: QuantityKind::GeometricArea,
                value: QuantityValue::new(8.0, EngineeringUnit::M2).unwrap(),
                source: source(&project, "K5"),
            },
            QuantityInput::DirectGeometry {
                element_id: "K6".into(),
                quantity_type: QuantityKind::PerimeterLength,
                value: QuantityValue::new(9.0, EngineeringUnit::M).unwrap(),
                source: source(&project, "K6"),
            },
            QuantityInput::DirectGeometry {
                element_id: "K7".into(),
                quantity_type: QuantityKind::CircumferenceLength,
                value: QuantityValue::new(10.0, EngineeringUnit::M).unwrap(),
                source: source(&project, "K7"),
            },
        ],
    )
    .unwrap();

    let mut full_expected = BTreeMap::new();
    full_expected.insert(
        QuantityKind::ConcreteVolume,
        QuantityValue::new(5.0, EngineeringUnit::M3).unwrap(),
    );
    full_expected.insert(
        QuantityKind::ReinforcementMass,
        QuantityValue::new(20.0, EngineeringUnit::Kg).unwrap(),
    );
    full_expected.insert(
        QuantityKind::FormworkArea,
        QuantityValue::new(12.0, EngineeringUnit::M2).unwrap(),
    );
    full_expected.insert(
        QuantityKind::GeometricLength,
        QuantityValue::new(7.0, EngineeringUnit::M).unwrap(),
    );
    full_expected.insert(
        QuantityKind::GeometricArea,
        QuantityValue::new(8.0, EngineeringUnit::M2).unwrap(),
    );
    full_expected.insert(
        QuantityKind::PerimeterLength,
        QuantityValue::new(9.0, EngineeringUnit::M).unwrap(),
    );
    full_expected.insert(
        QuantityKind::CircumferenceLength,
        QuantityValue::new(10.0, EngineeringUnit::M).unwrap(),
    );

    let full_recon = all_kinds_report.reconcile(&full_expected);
    assert!(full_recon.is_consistent);
    assert!(full_recon.diagnostics.is_empty());
}

#[test]
fn test_empty_geometry_model_completeness_is_failed() {
    let project = project();
    let empty_model = GeometryModel::new();

    for policy in [MeasurementPolicy::Strict, MeasurementPolicy::Permissive] {
        let report =
            extract_geometry_measurements_with_policy(&empty_model, &project, None, policy)
                .unwrap();
        assert_eq!(report.total_entity_count, 0);
        assert_eq!(report.measured_entity_count, 0);
        assert_eq!(report.measurement_count, 0);
        assert_eq!(report.excluded_entity_count, 0);
        assert!(report.diagnostics.is_empty());
        assert_eq!(
            report.completeness,
            MeasurementCompleteness::Failed,
            "Empty geometry model must never be reported as Complete"
        );
    }
}
