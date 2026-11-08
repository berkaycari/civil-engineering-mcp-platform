use cemp_excel::{
    create_workbook, inspect_workbook, table_from_inspection, table_to_worksheet_spec, CellValue,
    WorkbookSpec, WorksheetSpec,
};
use cemp_units::{
    EngineeringTable, EngineeringUnit, QuantityValue, SourceCoordinate, TableCell, TableCellValue,
    TableColumn, TableDataType, TableDefinition, TableProvenance, TableRow,
};

#[test]
fn round_trips_multiple_worksheets_and_cell_types() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("inspection.xlsx");
    create_workbook(
        &path,
        &WorkbookSpec {
            worksheets: vec![
                WorksheetSpec {
                    name: "Inputs".into(),
                    rows: vec![
                        vec![CellValue::Text("Count".into()), CellValue::Number(4.0)],
                        vec![CellValue::Text("Enabled".into()), CellValue::Boolean(true)],
                    ],
                },
                WorksheetSpec {
                    name: "Empty".into(),
                    rows: vec![vec![CellValue::Empty]],
                },
            ],
        },
    )
    .unwrap();

    let inspection = inspect_workbook(&path).unwrap();
    assert_eq!(
        inspection
            .worksheets
            .iter()
            .map(|sheet| sheet.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Inputs", "Empty"]
    );
    assert_eq!(inspection.worksheets[0].cells.len(), 4);
    assert_eq!(inspection.worksheets[1].cells.len(), 0);
    assert!(!inspection.formula_recalculation_supported);
}

#[test]
fn round_trips_engineering_table_with_units_coordinates_and_provenance() {
    let mut table = EngineeringTable::new(TableDefinition {
        id: "beam-schedule".into(),
        name: "Beam Schedule".into(),
        worksheet: "Beams".into(),
        columns: vec![
            TableColumn {
                id: "length".into(),
                name: "Length".into(),
                data_type: TableDataType::Quantity(EngineeringUnit::Mm),
                required: true,
            },
            TableColumn {
                id: "mass".into(),
                name: "Mass".into(),
                data_type: TableDataType::Quantity(EngineeringUnit::Kg),
                required: false,
            },
        ],
        provenance: Some(TableProvenance {
            project_id: Some("CEMP-1234".into()),
            project_revision: Some(7),
        }),
    });
    table.add_row(TableRow {
        id: "B-01".into(),
        cells: vec![
            TableCell {
                value: TableCellValue::Quantity(
                    QuantityValue::new(1250.0, EngineeringUnit::Mm).unwrap(),
                ),
                source: Some(SourceCoordinate {
                    worksheet: "source".into(),
                    row: 3,
                    column: 2,
                }),
            },
            TableCell {
                value: TableCellValue::Quantity(
                    QuantityValue::new(250.0, EngineeringUnit::Kg).unwrap(),
                ),
                source: None,
            },
        ],
    });
    assert!(table.validate().is_empty());

    let worksheet = table_to_worksheet_spec(&table).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("beams.xlsx");
    create_workbook(
        &path,
        &WorkbookSpec {
            worksheets: vec![worksheet],
        },
    )
    .unwrap();
    let inspection = inspect_workbook(&path).unwrap();
    let imported = table_from_inspection(
        &inspection.worksheets[0],
        "beam-schedule",
        table.definition.provenance.clone(),
    )
    .unwrap();
    assert_eq!(imported.definition.provenance, table.definition.provenance);
    assert_eq!(imported.rows[0].id, "B-01");
    assert_eq!(
        imported.rows[0].cells[0].value,
        TableCellValue::Quantity(QuantityValue::new(1250.0, EngineeringUnit::Mm).unwrap())
    );
    assert_eq!(
        imported.rows[0].cells[0].source,
        Some(SourceCoordinate {
            worksheet: "Beams".into(),
            row: 1,
            column: 1,
        })
    );
}

#[test]
fn rejects_table_type_mismatch_before_writing() {
    let table = EngineeringTable {
        definition: TableDefinition {
            id: "invalid".into(),
            name: "Invalid".into(),
            worksheet: "Invalid".into(),
            columns: vec![TableColumn {
                id: "length".into(),
                name: "Length".into(),
                data_type: TableDataType::Quantity(EngineeringUnit::M),
                required: true,
            }],
            provenance: None,
        },
        rows: vec![TableRow {
            id: "R-1".into(),
            cells: vec![TableCell {
                value: TableCellValue::Text("not a quantity".into()),
                source: None,
            }],
        }],
    };
    assert!(table_to_worksheet_spec(&table).is_err());
}
