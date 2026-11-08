use cemp_excel::{
    create_workbook, extract_geometry_measurements, quantity_report_table, read_quantity_report,
    table_to_worksheet_spec, write_quantity_report, CellValue, QuantityDiagnostic, QuantityInput,
    QuantityKind, QuantityReport, QuantitySource, ValidationStatus, WorkbookSpec,
};
use cemp_geometry::{GeometryEntity, GeometryModel, LineSegment2, Point2};
use cemp_project::{Project, UnitSystemPreset};
use cemp_units::{EngineeringUnit, LengthMeter, QuantityValue};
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
    assert!(diagnostics.iter().any(|diagnostic| matches!(
        diagnostic,
        cemp_excel::GeometryDiagnostic::MissingSource { .. }
    )));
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
