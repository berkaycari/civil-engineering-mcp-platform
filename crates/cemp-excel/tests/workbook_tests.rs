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
    let imported = table_from_inspection(&inspection.worksheets[0]).unwrap();
    assert_eq!(imported.definition.provenance, table.definition.provenance);
    assert_eq!(imported.rows[0].id, "B-01");
    assert_eq!(
        imported.rows[0].cells[0].value,
        TableCellValue::Quantity(QuantityValue::new(1250.0, EngineeringUnit::Mm).unwrap())
    );
    assert_eq!(
        imported.rows[0].cells[0].source,
        Some(SourceCoordinate {
            worksheet: "source".into(),
            row: 3,
            column: 2,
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

#[test]
fn rejects_data_rows_without_row_ids() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("missing-row-id.xlsx");
    create_workbook(
        &path,
        &WorkbookSpec {
            worksheets: vec![WorksheetSpec {
                name: "Table".into(),
                rows: vec![
                    vec![
                        CellValue::Text("__cemp_metadata".into()),
                        CellValue::Text(
                            r#"{"id":"id","name":"Name","worksheet":"Table","provenance":null,"sources":{}}"#.into(),
                        ),
                    ],
                    vec![
                        CellValue::Text("__cemp_row_id".into()),
                        CellValue::Text("value|Value".into()),
                    ],
                    vec![CellValue::Empty, CellValue::Number(12.0)],
                ],
            }],
        },
    )
    .unwrap();
    let inspection = inspect_workbook(&path).unwrap();
    let error = table_from_inspection(&inspection.worksheets[0]).unwrap_err();
    assert!(error.to_string().contains("missing a row id"));
}

#[test]
fn rejects_integer_values_outside_exact_f64_integer_range() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("large-integer.xlsx");
    create_workbook(
        &path,
        &WorkbookSpec {
            worksheets: vec![WorksheetSpec {
                name: "Table".into(),
                rows: vec![
                    vec![
                        CellValue::Text("__cemp_metadata".into()),
                        CellValue::Text(
                            r#"{"id":"id","name":"Name","worksheet":"Table","provenance":null,"sources":{}}"#.into(),
                        ),
                    ],
                    vec![
                        CellValue::Text("__cemp_row_id".into()),
                        CellValue::Text("value|Value".into()),
                    ],
                    vec![
                        CellValue::Text("R-1".into()),
                        CellValue::Number(9_223_372_036_854_775_808.0),
                    ],
                ],
            }],
        },
    )
    .unwrap();
    let inspection = inspect_workbook(&path).unwrap();
    let error = table_from_inspection(&inspection.worksheets[0]).unwrap_err();
    assert!(error.to_string().contains("exact representable i64 range"));
}

#[test]
fn round_trips_lossless_i64_values() {
    let values = [12_i64, -12, 9_007_199_254_740_993, i64::MAX, i64::MIN];
    let mut table = EngineeringTable::new(TableDefinition {
        id: "integers".into(),
        name: "Integer values".into(),
        worksheet: "Integers".into(),
        columns: vec![TableColumn {
            id: "value".into(),
            name: "Value".into(),
            data_type: TableDataType::Integer,
            required: true,
        }],
        provenance: None,
    });
    for (index, value) in values.iter().enumerate() {
        table.add_row(TableRow {
            id: format!("R-{index}"),
            cells: vec![TableCell {
                value: TableCellValue::Integer(*value),
                source: None,
            }],
        });
    }

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("integers.xlsx");
    create_workbook(
        &path,
        &WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table).unwrap()],
        },
    )
    .unwrap();
    let inspection = inspect_workbook(&path).unwrap();
    let imported = table_from_inspection(&inspection.worksheets[0]).unwrap();
    let imported_values: Vec<_> = imported
        .rows
        .iter()
        .map(|row| match row.cells[0].value {
            TableCellValue::Integer(value) => value,
            ref value => panic!("expected integer, got {value:?}"),
        })
        .collect();
    assert_eq!(imported_values, values);
}

#[test]
fn external_worksheet_without_cemp_metadata_maps_cleanly_with_units() {
    use cemp_excel::{
        read_external_table_from_worksheet, Cell, CellValue, ExternalTableReadOptions,
        WorksheetInspection,
    };
    use cemp_units::EngineeringUnit;

    let inspection = WorksheetInspection {
        name: "Parcalar".into(),
        row_count: 4,
        column_count: 4,
        cells: vec![
            Cell {
                row: 0,
                column: 0,
                value: CellValue::Text("DASK 2026 Schedule".into()),
            },
            Cell {
                row: 1,
                column: 0,
                value: CellValue::Text("Part Code".into()),
            },
            Cell {
                row: 1,
                column: 1,
                value: CellValue::Text("Length (mm)".into()),
            },
            Cell {
                row: 1,
                column: 2,
                value: CellValue::Text("Mass".into()),
            },
            Cell {
                row: 1,
                column: 3,
                value: CellValue::Text("Count".into()),
            },
            Cell {
                row: 2,
                column: 0,
                value: CellValue::Text("B-01".into()),
            },
            Cell {
                row: 2,
                column: 1,
                value: CellValue::Number(120.5),
            },
            Cell {
                row: 2,
                column: 2,
                value: CellValue::Number(4.8),
            },
            Cell {
                row: 2,
                column: 3,
                value: CellValue::Number(12.0),
            },
            Cell {
                row: 3,
                column: 0,
                value: CellValue::Text("B-02".into()),
            },
            Cell {
                row: 3,
                column: 1,
                value: CellValue::Number(80.0),
            },
            Cell {
                row: 3,
                column: 2,
                value: CellValue::Number(3.2),
            },
            Cell {
                row: 3,
                column: 3,
                value: CellValue::Number(8.0),
            },
        ],
    };

    let mut column_units = std::collections::BTreeMap::new();
    column_units.insert("Mass".into(), "kg".into());
    let opts = ExternalTableReadOptions {
        header_row_index: Some(1),
        id_column: Some("Part Code".into()),
        column_units,
        ..ExternalTableReadOptions::default()
    };

    let table = read_external_table_from_worksheet(&inspection, &opts).unwrap();
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0].id, "B-01");
    assert_eq!(
        table.definition.columns[1].data_type,
        TableDataType::Quantity(EngineeringUnit::parse("mm").unwrap())
    );
    assert_eq!(
        table.definition.columns[2].data_type,
        TableDataType::Quantity(EngineeringUnit::parse("kg").unwrap())
    );
    assert_eq!(
        table.definition.columns[3].data_type,
        TableDataType::Integer
    );
}
